//! The form that exports a raster layer to a GeoTIFF, PNG, or RAW file: the
//! content, the format, the region, the projection, the size, the values, and
//! the name of the file, with a preview of the image.

use std::sync::Arc;

use eframe::egui::{self, Align2, Rect, Sense, pos2, vec2};
use vale_import::geotiff;
use vale_sphere::{ProjectionKind, ProjectionSpec};
use vale_store::{RasterId, World};
use vale_terrain::math::dir_to_lonlat;
use vale_terrain::{Bands, LonLatBounds};

use super::export_form::SHARE;
use super::pad::atlas::{
    AZIMUTH, CENTER_LATITUDE, CENTER_LONGITUDE, FIRST_PARALLEL, OBLIQUE, PROJECTION, RESOLUTION,
    SECOND_PARALLEL, spec_rows,
};
use super::pad::geometry::{ROW, Rects, TOUCH, WidthClass};
use super::pad::height_range::range_text;
use super::pad::theme;
use super::pad::widgets::{self, BODY_PAD, Controls};
use super::{Action, AppState, NOT_A_NUMBER, atlas, dock, export_form};
use crate::atlas::{lat_text as center_lat, lon_text as center_lon, parse_degrees};
use crate::export_stats::LevelStats;
use crate::globe::export::{
    Content, DEFAULT_DPI, DPI, MAX_SIDE, RasterExport, RasterFormat, ValueRange, data_values,
};
use crate::globe::export_plane::{Plane, Warp, equirectangular};
use crate::world;

/// The colors of the preview pixels below and above the value range.
const CLIPPED_BELOW: egui::Color32 = egui::Color32::from_rgb(0x3b, 0x82, 0xf6);
const CLIPPED_ABOVE: egui::Color32 = egui::Color32::from_rgb(0xe5, 0x48, 0x4d);

/// The row of the panel and the button of the tool bar that open the form.
pub const EXPORT_LAYER: &str = "Export layer…";
pub const TITLE: &str = "Export layer";
pub const CANCEL: &str = "Cancel";
pub const EXPORT: &str = "Export…";
pub const CANCEL_EXPORT: &str = "Cancel export";
pub const IMAGE: &str = "Image";
/// The choices of the image, in the order of `CONTENT_MODES`.
pub const CONTENTS: [&str; 2] = ["Grayscale", "Colors"];
const CONTENT_MODES: [Content; 2] = [Content::Levels, Content::Colors];
pub const FORMAT: &str = "Format";
pub const REGION: &str = "Region";
pub const SIZE: &str = "Size";
pub const VALUES: &str = "Values";
pub const NAME: &str = "Name";
pub const DETAILS: &str = "Details";
pub const PREVIEW: &str = "Preview";
/// The families of the formats. An image in colors has the first two.
pub const FORMATS: [&str; 3] = ["GeoTIFF", "PNG", "RAW"];
pub const DEPTH: &str = "Depth";
pub const GEOTIFF_DEPTHS: [&str; 2] = ["16-bit", "32-bit float"];
pub const PNG_DEPTHS: [&str; 2] = ["16-bit", "8-bit"];
/// The choices of the region, in the order of `REGION_MODES`.
pub const REGIONS: [&str; 3] = ["Whole world", "Current view", "Custom"];
const REGION_MODES: [RegionMode; 3] = [RegionMode::World, RegionMode::View, RegionMode::Custom];
pub const WEST: &str = "West";
pub const EAST: &str = "East";
pub const SOUTH: &str = "South";
pub const NORTH: &str = "North";
pub const BOUNDS: &str = "Bounds";
pub const WIDTH_FIELD: &str = "Width";
pub const HEIGHT_FIELD: &str = "Height";
pub const KEEP_PROPORTIONS: &str = "Keep proportions";
pub const SCALE: &str = "Scale";
pub const PRESET: &str = "Preset";
/// The presets of the size. The first three scale the native size, and the
/// others are widths.
pub const PRESETS: [&str; 8] = [
    "Full", "1/2", "1/4", "1,024", "2,048", "4,096", "8,192", "16,384",
];
const PRESET_WIDTHS: [usize; 5] = [1024, 2048, 4096, 8192, 16384];
/// The choices of the values.
pub const RANGES: [&str; 3] = ["Layer range", "Data range", "Custom"];
pub const LOWEST: &str = "Lowest";
pub const HIGHEST: &str = "Highest";
pub const RANGE: &str = "Range";
pub const IMAGE_SIZE: &str = "Image size";
pub const PIXEL_SIZE: &str = "Pixel size";
pub const FILE_SIZE: &str = "File size";
pub const LEVEL_STEP: &str = "Level step";
pub const CLIPPED: &str = "Clipped";
pub const NONE: &str = "None";
/// The value of a detail that waits for the levels of the region.
pub const NO_VALUE: &str = "–";
pub const PIXELS: &str = "px";
pub const DOTS_PER_INCH: &str = "dpi";
pub const DEGREES: &str = "°";
pub const PERCENT: &str = "%";
pub const SIZE_ERROR: &str = "The width and the height must be from 1 to 65,536.";
pub const RANGE_ERROR: &str = "The lowest value must be below the highest value.";
pub const RESOLUTION_ERROR: &str = "The resolution must be from 36 to 1,200.";
/// The warning before an export of a GeoTIFF that has no place.
pub const NO_PLACE: &str = "A GeoTIFF cannot store the location of an oblique projection.";
pub const NAME_ERROR: &str = "Enter a name.";
/// The width of the form in the iPad layout.
pub const WIDTH: f32 = 540.0;
/// The ID of the card of the form.
pub const CARD: &str = "raster-export-form";
/// The least and the most height of the preview.
const PREVIEW_HEIGHT: (f32, f32) = (96.0, 180.0);
/// The most pixels of a preview in a projection.
const PROJECTED_PREVIEW: (f64, f64) = (768.0, 384.0);
/// The space below the last row.
const BOTTOM: f32 = 20.0;

/// The control name of a choice of a segmented control of the form.
pub fn choice_name(group: &str, choice: &str) -> String {
    widgets::choice_row_name(group, choice)
}

/// The size of the image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SizeMode {
    /// One pixel at the equator is one texel.
    Native,
    /// A percent of the native size.
    Scale(f64),
    /// The width and the height.
    Fixed(usize, usize),
}

/// The region of the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionMode {
    World,
    /// The bounds of the globe or the flat view when the form opened.
    View,
    Custom,
}

/// The export settings of a raster layer that the session keeps.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerExportSettings {
    pub content: Content,
    pub projection: ProjectionSpec,
    /// The dots per inch of an image in colors.
    pub dpi: u32,
    pub format: RasterFormat,
    pub size: SizeMode,
    pub keep_proportions: bool,
    pub range: ValueRange,
    pub region: RegionMode,
    pub custom: LonLatBounds,
    /// The bounds of the view of the last form.
    pub view: Option<LonLatBounds>,
    /// The file name with no extension. `None`: the default name.
    pub name: Option<String>,
}

impl Default for LayerExportSettings {
    fn default() -> Self {
        LayerExportSettings {
            content: Content::default(),
            projection: equirectangular(),
            dpi: DEFAULT_DPI,
            format: RasterFormat::default(),
            size: SizeMode::Native,
            keep_proportions: true,
            range: ValueRange::Layer,
            region: RegionMode::World,
            custom: LonLatBounds::WORLD,
            view: None,
            name: None,
        }
    }
}

impl LayerExportSettings {
    /// The settings that give `options`.
    pub fn of(options: RasterExport) -> Self {
        let world = options.bounds.is_world();
        LayerExportSettings {
            content: options.content,
            projection: options.projection,
            dpi: options.dpi,
            format: options.format,
            size: options
                .size
                .map_or(SizeMode::Native, |(w, h)| SizeMode::Fixed(w, h)),
            range: options.range,
            region: if world {
                RegionMode::World
            } else {
                RegionMode::Custom
            },
            custom: options.bounds,
            ..LayerExportSettings::default()
        }
    }

    pub fn bounds(&self) -> LonLatBounds {
        match self.region {
            RegionMode::World => LonLatBounds::WORLD,
            RegionMode::View => self.view.unwrap_or(LonLatBounds::WORLD),
            RegionMode::Custom => self.custom,
        }
    }

    /// The place of the image in its projection.
    pub fn plane(&self) -> Result<Plane, &'static str> {
        Plane::new(self.projection, self.bounds())
    }

    /// The native size of the image, or one pixel with no image.
    fn native(&self, face_size: usize) -> (usize, usize) {
        self.plane().map_or((1, 1), |p| p.native_size(face_size))
    }

    /// The options of an export of a layer with `face_size` texels along
    /// one side of a face.
    pub fn resolve(&self, face_size: usize) -> RasterExport {
        let bounds = self.bounds();
        let size = match self.size {
            SizeMode::Native => None,
            SizeMode::Scale(percent) => Some(scaled(self.native(face_size), percent)),
            SizeMode::Fixed(w, h) => Some((w, h)),
        };
        RasterExport {
            content: self.content,
            projection: self.projection,
            dpi: self.dpi,
            format: self.format,
            size,
            range: self.range,
            bounds,
        }
    }
}

/// `native` at `percent`.
fn scaled((w, h): (usize, usize), percent: f64) -> (usize, usize) {
    let side = |n: usize| ((n as f64 * percent / 100.0).round() as usize).max(1);
    (side(w), side(h))
}

/// The export of a raster layer that the form asks the host to write.
#[derive(Clone, Debug, PartialEq)]
pub struct RasterExportSpec {
    pub id: RasterId,
    pub export: RasterExport,
    /// The file name with its extension.
    pub name: String,
}

/// The number of a field, or `None`.
fn number(text: &str) -> Option<f64> {
    let value = text.trim().replace([',', '°', '%'], "").parse::<f64>().ok();
    value.filter(|value| value.is_finite())
}

/// The dots per inch of a field, or `None`.
fn dpi(text: &str) -> Option<u32> {
    let value = text.trim().replace(',', "").parse::<u32>().ok();
    value.filter(|dpi| (DPI.0..=DPI.1).contains(dpi))
}

/// The width or the height of a field, or `None`.
fn side(text: &str) -> Option<usize> {
    let value = text.trim().replace(',', "").parse::<usize>().ok();
    value.filter(|side| (1..=MAX_SIDE).contains(side))
}

/// A number with at most `decimals` decimals, with no zeros at the end.
fn short_number(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    let text = match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_string(),
        false => text,
    };
    if text == "-0" { "0".to_string() } else { text }
}

/// The percent of `width` in `native`, for example "33.3".
fn percent_text(width: usize, native: usize) -> String {
    short_number(width as f64 / native.max(1) as f64 * 100.0, 1)
}

/// A longitude, for example "10° W" or "180°".
pub fn lon_text(lon: f64) -> String {
    let lon = (lon + 180.0).rem_euclid(360.0) - 180.0;
    let lon = if lon <= -180.0 { 180.0 } else { lon };
    let text = short_number(lon.abs(), 1);
    match text.as_str() {
        "0" | "180" => format!("{text}°"),
        _ if lon < 0.0 => format!("{text}° W"),
        _ => format!("{text}° E"),
    }
}

/// A latitude, for example "20° S" or "0°".
pub fn lat_text(lat: f64) -> String {
    let text = short_number(lat.abs(), 1);
    match text.as_str() {
        "0" => "0°".to_string(),
        _ if lat < 0.0 => format!("{text}° S"),
        _ => format!("{text}° N"),
    }
}

/// The bounds as a text, for example "10° W – 40° E, 20° S – 60° N".
pub fn bounds_text(b: &LonLatBounds) -> String {
    let (west, east) = match b.lon_span() >= 360.0 {
        true => ("180° W".to_string(), "180° E".to_string()),
        false => (lon_text(b.west), lon_text(b.east)),
    };
    format!(
        "{west} – {east}, {} – {}",
        lat_text(b.south),
        lat_text(b.north)
    )
}

/// The size of a file as a text, for example "64 MB". A compressed file is
/// "Up to" the size.
pub fn file_size_text(bytes: u64, compressed: bool) -> String {
    let bytes = bytes as f64;
    let size = if bytes < 1e6 {
        format!(
            "{} kB",
            world::grouped((bytes / 1e3).ceil().max(1.0) as u64)
        )
    } else if bytes < 1e9 {
        format!("{} MB", world::grouped((bytes / 1e6).round() as u64))
    } else {
        format!("{} GB", short_number(bytes / 1e9, 1))
    };
    match compressed {
        true => format!("Up to {size}"),
        false => size,
    }
}

/// The ground size of a pixel at the equator of an image of `size` pixels
/// in `bounds`, for example "about 4.9 km", or "4.9 × 2.4 km" if the sides
/// differ by more than 1%.
pub fn pixel_size_text(bounds: &LonLatBounds, (w, h): (usize, usize), world: &World) -> String {
    let across = bounds.lon_span().to_radians() / w.max(1) as f64;
    let along = bounds.lat_span().to_radians() / h.max(1) as f64;
    pixel_text(across, along, world)
}

/// The size of a pixel of `across` by `along` on a sphere of radius 1.
fn pixel_text(across: f64, along: f64, world: &World) -> String {
    let (across, along) = (across * world.radius_km, along * world.radius_km);
    let a = world::short_distance(across, world.units);
    if (across - along).abs() <= 0.01 * across.max(along) {
        return format!("about {a}");
    }
    let b = world::short_distance(along, world.units);
    let unit = |text: &str| {
        text.rsplit_once(' ')
            .map(|(n, u)| (n.to_string(), u.to_string()))
    };
    match (unit(&a), unit(&b)) {
        (Some((number, ua)), Some((_, ub))) if ua == ub => format!("{number} × {b}"),
        _ => format!("{a} × {b}"),
    }
}

/// The read-only facts of the export of the form.
#[derive(Clone, Debug, PartialEq)]
pub struct Details {
    pub image_size: String,
    pub pixel_size: String,
    pub file_size: String,
    /// `None` for a float format and for colors.
    pub level_step: Option<String>,
    /// `None` for a float format and for colors.
    pub clipped: Option<String>,
    /// The values of the lowest and the highest level, as a text.
    pub range: String,
}

/// The share of the pixels as a percent, for example "0.4%".
fn share_text(share: f64) -> String {
    let percent = share * 100.0;
    if percent < 0.05 {
        "< 0.1%".to_string()
    } else {
        format!("{}%", short_number(percent, 1))
    }
}

/// The clipped shares as a text, for example "0.4% below, 1.2% above".
pub fn clipped_text((below, above): (f64, f64)) -> String {
    match (below > 0.0, above > 0.0) {
        (false, false) => NONE.to_string(),
        (true, false) => format!("{} below", share_text(below)),
        (false, true) => format!("{} above", share_text(above)),
        (true, true) => format!("{} below, {} above", share_text(below), share_text(above)),
    }
}

/// The cached picture of the preview, and what it shows.
struct Preview {
    key: PreviewKey,
    texture: egui::TextureHandle,
}

#[derive(Clone, Copy, PartialEq)]
struct PreviewKey {
    content: Content,
    plane: Plane,
    /// The address of the level stats.
    stats: usize,
    format: RasterFormat,
    /// The map levels of the ends of the values, as bits.
    low: u64,
    high: u64,
}

/// The state of the export form of a raster layer.
pub struct RasterExportForm {
    pub id: RasterId,
    pub settings: LayerExportSettings,
    /// The texels along one side of a face of the layer.
    pub face_size: usize,
    /// The values of the lowest and the highest level of the layer.
    pub layer: (f64, f64),
    pub unit: String,
    pub width: String,
    pub height: String,
    pub scale: String,
    /// West, east, south, and north.
    pub sides: [String; 4],
    pub lowest: String,
    pub highest: String,
    /// The file name with no extension.
    pub name: String,
    /// The default file name with no extension.
    pub default_name: String,
    /// The dots per inch.
    pub dpi: String,
    /// The colors of the layer, for the preview.
    pub bands: Bands,
    /// The list of the projections is open.
    kinds: bool,
    /// The error of the last export of the form.
    pub error: Option<String>,
    /// True after the form has the bounds of the view.
    view_taken: bool,
    preview: Option<Preview>,
}

/// The bounds of the globe or the flat view, or `None` with no view.
pub fn view_bounds(state: &AppState) -> Option<LonLatBounds> {
    let rect = state.globe.rect;
    if !(rect.width() > 0.0 && rect.height() > 0.0) {
        return None;
    }
    let region = crate::globe::region::region_of_box(&state.globe, rect)?;
    let round = |v: f64| (v * 100.0).round() / 100.0;
    let bounds = if region.width >= 360.0 {
        LonLatBounds {
            south: round(region.south).max(-90.0),
            north: round(region.north).min(90.0),
            ..LonLatBounds::WORLD
        }
    } else {
        let west = round(region.west);
        LonLatBounds::from_degrees(
            west,
            west + round(region.width),
            round(region.south).max(-90.0),
            round(region.north).min(90.0),
        )
    };
    bounds.check().ok().map(|_| bounds)
}

/// The default file name of an export of a layer, with no extension: the
/// name of the world and the name of the layer.
pub fn default_name(state: &AppState, id: RasterId) -> String {
    let world = state.doc.project.world.name.trim();
    let layer = state.doc.project.raster_layer(id);
    let layer = layer.map_or("", |l| l.name.trim());
    let name = [world, layer]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let name = crate::session::export_stem(&name);
    if name.is_empty() {
        "raster".to_string()
    } else {
        name
    }
}

impl RasterExportForm {
    /// The form of layer `id` with the settings of the layer for the
    /// session, and the bounds of the view of this moment.
    pub fn open(state: &AppState, id: RasterId) -> Option<Self> {
        let raster = state.doc.project.raster(id)?;
        let settings = state.layer_exports.get(&id).cloned().unwrap_or_default();
        let mut form = Self::new(
            id,
            settings,
            raster.face_size as usize,
            (raster.value_min, raster.value_max),
            &raster.unit,
            default_name(state, id),
        );
        form.bands = crate::session::bands_of(raster);
        if let Some(view) = view_bounds(state) {
            form.set_view(view);
        }
        Some(form)
    }

    pub fn new(
        id: RasterId,
        settings: LayerExportSettings,
        face_size: usize,
        layer: (f64, f64),
        unit: &str,
        default_name: String,
    ) -> Self {
        let name = settings
            .name
            .clone()
            .unwrap_or_else(|| default_name.clone());
        let mut form = RasterExportForm {
            id,
            dpi: settings.dpi.to_string(),
            bands: Bands::default(),
            kinds: false,
            settings,
            face_size,
            layer,
            unit: unit.to_string(),
            width: String::new(),
            height: String::new(),
            scale: String::new(),
            sides: Default::default(),
            lowest: String::new(),
            highest: String::new(),
            name,
            default_name,
            error: None,
            view_taken: false,
            preview: None,
        };
        form.sync_size();
        form.sync_sides();
        let (lo, hi) = match form.settings.range {
            ValueRange::Custom(lo, hi) => (lo, hi),
            _ => layer,
        };
        form.lowest = short_number(lo, 6);
        form.highest = short_number(hi, 6);
        form
    }

    /// The native size of the image.
    pub fn native(&self) -> (usize, usize) {
        self.settings.native(self.face_size)
    }

    /// The width of the image over its height.
    fn aspect(&self) -> f64 {
        self.settings.plane().map_or(2.0, |p| p.aspect())
    }

    /// Bounds that hold each place in the image.
    fn cover(&self) -> LonLatBounds {
        let plane = self.settings.plane();
        plane.map_or(self.settings.bounds(), |p| p.cover)
    }

    fn colors(&self) -> bool {
        self.settings.content == Content::Colors
    }

    /// True if the image has levels with a lowest and a highest value.
    fn has_levels(&self) -> bool {
        !self.colors() && !self.settings.format.is_float()
    }

    /// Sets the content. An image in colors has square pixels, and it is not
    /// a RAW file.
    pub fn set_content(&mut self, content: Content) {
        self.settings.content = content;
        if self.colors() {
            if self.settings.format == RasterFormat::Raw16 {
                self.settings.format = RasterFormat::Png16;
            }
            if !self.settings.keep_proportions {
                self.set_keep_proportions(true);
            }
            self.sync_size();
        }
    }

    /// Sets the projection. A size with fixed proportions follows it.
    pub fn set_projection(&mut self, spec: ProjectionSpec) {
        self.settings.projection = spec.normalized();
        self.refit();
    }

    /// Sets the kind of the projection, with its center on the region.
    pub fn set_projection_kind(&mut self, kind: ProjectionKind) {
        let spec = match kind {
            ProjectionKind::Equirectangular => equirectangular(),
            kind => self.settings.projection.with_kind(kind),
        };
        self.set_projection(self.centered(spec));
    }

    /// The projection with its center and its parallels in the region. The
    /// whole world and an equirectangular image keep their center.
    fn centered(&self, spec: ProjectionSpec) -> ProjectionSpec {
        let kind = spec.kind;
        if self.settings.region == RegionMode::World || kind == ProjectionKind::Equirectangular {
            return spec;
        }
        let b = self.settings.bounds();
        let sixth = b.lat_span() / 6.0;
        ProjectionSpec {
            lon0: (b.west + b.east) / 2.0,
            lat0: (b.south + b.north) / 2.0,
            lat1: b.south + sixth,
            lat2: b.north - sixth,
            ..spec
        }
    }

    /// The bounds of an equirectangular region set its longitudes.
    fn has_longitude(&self) -> bool {
        self.settings.projection.kind != ProjectionKind::Equirectangular
            || self.settings.bounds().lon_span() >= 360.0
    }

    /// Sets the dots per inch as the user types them.
    pub fn set_dpi(&mut self, text: &str) {
        self.dpi = text.to_string();
        if let Some(dpi) = dpi(text) {
            self.settings.dpi = dpi;
        }
    }

    /// The size of the image of the settings.
    pub fn size(&self) -> (usize, usize) {
        self.settings
            .resolve(self.face_size)
            .size_for(self.face_size)
    }

    /// Writes the size of the settings in the size fields.
    fn sync_size(&mut self) {
        let (w, h) = self.size();
        self.width = w.to_string();
        self.height = h.to_string();
        self.scale = percent_text(w, self.native().0);
    }

    /// Writes the custom bounds in the fields of the sides.
    fn sync_sides(&mut self) {
        let b = self.settings.custom;
        let east = if b.east > 180.0 {
            b.east - 360.0
        } else {
            b.east
        };
        self.sides = [b.west, east, b.south, b.north].map(|v| short_number(v, 2));
    }

    /// Takes the bounds of the view. A form of the view gets the size of
    /// the new bounds.
    pub fn set_view(&mut self, view: LonLatBounds) {
        self.view_taken = true;
        self.settings.view = Some(view);
        if self.settings.region == RegionMode::View {
            self.refit();
        }
    }

    pub fn set_format(&mut self, format: RasterFormat) {
        self.settings.format = format;
    }

    /// Sets the width as the user types it. With Keep proportions, the
    /// height follows.
    pub fn set_width(&mut self, text: &str) {
        self.width = text.to_string();
        let Some(w) = side(text) else {
            return;
        };
        let h = if self.settings.keep_proportions {
            let h = ((w as f64 / self.aspect()).round() as usize).max(1);
            self.height = h.to_string();
            h
        } else {
            side(&self.height).unwrap_or(self.size().1)
        };
        self.settings.size = SizeMode::Fixed(w, h);
        self.scale = percent_text(w, self.native().0);
    }

    /// Sets the height as the user types it. With Keep proportions, the
    /// width follows.
    pub fn set_height(&mut self, text: &str) {
        self.height = text.to_string();
        let Some(h) = side(text) else {
            return;
        };
        let w = if self.settings.keep_proportions {
            let w = ((h as f64 * self.aspect()).round() as usize).max(1);
            self.width = w.to_string();
            w
        } else {
            side(&self.width).unwrap_or(self.size().0)
        };
        self.settings.size = SizeMode::Fixed(w, h);
        self.scale = percent_text(w, self.native().0);
    }

    /// Sets the scale as the user types it. The width and the height
    /// follow.
    pub fn set_scale(&mut self, text: &str) {
        self.scale = text.to_string();
        let Some(percent) = number(text).filter(|p| *p > 0.0) else {
            return;
        };
        self.settings.size = match percent == 100.0 {
            true => SizeMode::Native,
            false => SizeMode::Scale(percent),
        };
        let (w, h) = self.size();
        self.width = w.to_string();
        self.height = h.to_string();
    }

    pub fn set_keep_proportions(&mut self, on: bool) {
        self.settings.keep_proportions = on;
        if on && let Some(w) = side(&self.width) {
            self.set_width(&w.to_string());
        }
    }

    /// Applies the preset at `index` of `PRESETS`. A width preset keeps
    /// the proportions.
    pub fn set_preset(&mut self, index: usize) {
        match index {
            0 => self.settings.size = SizeMode::Native,
            1 => self.settings.size = SizeMode::Scale(50.0),
            2 => self.settings.size = SizeMode::Scale(25.0),
            _ => {
                let Some(&width) = PRESET_WIDTHS.get(index - 3) else {
                    return;
                };
                self.settings.keep_proportions = true;
                self.set_width(&width.to_string());
            }
        }
        self.sync_size();
    }

    /// The preset of the size, if any.
    pub fn preset(&self) -> Option<usize> {
        match self.settings.size {
            SizeMode::Native => Some(0),
            SizeMode::Scale(50.0) => Some(1),
            SizeMode::Scale(25.0) => Some(2),
            SizeMode::Fixed(w, _) if self.settings.keep_proportions => {
                PRESET_WIDTHS.iter().position(|&p| p == w).map(|i| i + 3)
            }
            _ => None,
        }
    }

    /// Sets the region. A custom region starts with the bounds before it.
    pub fn set_region(&mut self, mode: RegionMode) {
        if mode == RegionMode::Custom && self.settings.region != RegionMode::Custom {
            self.settings.custom = self.settings.bounds();
            self.sync_sides();
        }
        self.settings.region = mode;
        self.set_projection(self.centered(self.settings.projection));
    }

    /// Sets a side of the custom bounds as the user types it: 0 west, 1
    /// east, 2 south, 3 north.
    pub fn set_side(&mut self, index: usize, text: &str) {
        if let Some(side) = self.sides.get_mut(index) {
            *side = text.to_string();
        }
        if let Some(bounds) = self.custom_bounds()
            && bounds.check().is_ok()
        {
            self.settings.custom = bounds;
            self.refit();
        }
    }

    /// The bounds of the fields of the sides, or `None` if a field is not a
    /// number.
    fn custom_bounds(&self) -> Option<LonLatBounds> {
        let [w, e, s, n] = [0, 1, 2, 3].map(|i| number(&self.sides[i]));
        Some(LonLatBounds::from_degrees(w?, e?, s?, n?))
    }

    /// Gives the size the new bounds: a fixed size with Keep proportions
    /// keeps its width.
    fn refit(&mut self) {
        if let SizeMode::Fixed(w, _) = self.settings.size
            && self.settings.keep_proportions
        {
            self.set_width(&w.to_string());
        }
        self.sync_size();
    }

    /// Sets the choice of the values. Custom values start with the values
    /// of the fields.
    pub fn set_range_mode(&mut self, index: usize) {
        self.settings.range = match index {
            0 => ValueRange::Layer,
            1 => ValueRange::Data,
            _ => {
                let (lo, hi) = (number(&self.lowest), number(&self.highest));
                ValueRange::Custom(lo.unwrap_or(self.layer.0), hi.unwrap_or(self.layer.1))
            }
        };
    }

    /// Sets the lowest value as the user types it.
    pub fn set_lowest(&mut self, text: &str) {
        self.lowest = text.to_string();
        self.read_range();
    }

    /// Sets the highest value as the user types it.
    pub fn set_highest(&mut self, text: &str) {
        self.highest = text.to_string();
        self.read_range();
    }

    fn read_range(&mut self) {
        if let (Some(lo), Some(hi)) = (number(&self.lowest), number(&self.highest)) {
            self.settings.range = ValueRange::Custom(lo, hi);
        }
    }

    /// The error of the fields of the form, one sentence.
    pub fn problem(&self) -> Option<String> {
        if self.settings.region == RegionMode::Custom {
            let Some(bounds) = self.custom_bounds() else {
                return Some(NOT_A_NUMBER.to_string());
            };
            if let Err(why) = bounds.check() {
                return Some(why.to_string());
            }
        }
        if side(&self.width).is_none() || side(&self.height).is_none() {
            return Some(SIZE_ERROR.to_string());
        }
        if number(&self.scale).is_none_or(|p| p <= 0.0) {
            return Some(NOT_A_NUMBER.to_string());
        }
        if let Err(why) = self.settings.plane() {
            return Some(why.to_string());
        }
        if self.colors() && dpi(&self.dpi).is_none() {
            return Some(RESOLUTION_ERROR.to_string());
        }
        if self.has_levels()
            && let ValueRange::Custom(..) = self.settings.range
        {
            match (number(&self.lowest), number(&self.highest)) {
                (Some(lo), Some(hi)) if lo >= hi => return Some(RANGE_ERROR.to_string()),
                (Some(_), Some(_)) => {}
                _ => return Some(NOT_A_NUMBER.to_string()),
            }
        }
        if self.name.trim().is_empty() {
            return Some(NAME_ERROR.to_string());
        }
        None
    }

    /// The warning before the export, one sentence.
    pub fn warning(&self) -> Option<&'static str> {
        let s = &self.settings;
        let oblique = s.format.georeferenced() && !geotiff::describes(&s.projection);
        oblique.then_some(NO_PLACE)
    }

    pub fn can_export(&self) -> bool {
        self.problem().is_none()
    }

    /// The options of the export.
    pub fn export(&self) -> RasterExport {
        self.settings.resolve(self.face_size)
    }

    /// The file name with the extension of the format.
    pub fn file_name(&self) -> String {
        format!("{}.{}", self.name.trim(), self.settings.format.ext())
    }

    pub fn spec(&self) -> RasterExportSpec {
        RasterExportSpec {
            id: self.id,
            export: self.export(),
            name: self.file_name(),
        }
    }

    /// The settings that the session keeps for the layer.
    pub fn remembered(&self) -> LayerExportSettings {
        let name = self.name.trim();
        LayerExportSettings {
            name: (name != self.default_name).then(|| name.to_string()),
            ..self.settings.clone()
        }
    }

    /// The values of the lowest and the highest level of the image, or
    /// `None` while the range of the data is not known.
    pub fn values(&self, stats: Option<&LevelStats>) -> Option<(f64, f64)> {
        match self.settings.range {
            ValueRange::Layer => Some(self.layer),
            ValueRange::Data => stats.map(|s| data_values(s.range, self.layer)),
            ValueRange::Custom(lo, hi) => Some((lo, hi)),
        }
    }

    /// The map level of a value.
    fn map_level(&self, value: f64) -> f64 {
        let (lo, hi) = self.layer;
        (value - lo) / (hi - lo) * 65535.0
    }

    /// The facts of the export. `stats` are the levels of the bounds of
    /// the form, or `None` while they load.
    pub fn details(&self, world: &World, stats: Option<&LevelStats>) -> Details {
        let format = self.settings.format;
        let (w, h) = self.size();
        let grouped = |n: usize| world::grouped(n as u64);
        let bytes = match self.colors() {
            true => 4,
            false => format.bytes_per_pixel(),
        };
        let bytes = (w * h * bytes) as u64;
        let compressed = format != RasterFormat::Raw16;
        let values = self.values(stats);
        let unit = self.unit.as_str();
        let level_step = values.map_or(NO_VALUE.to_string(), |(lo, hi)| {
            let step = world::three_significant((hi - lo) / f64::from(format.max_level()));
            match unit.is_empty() {
                true => step,
                false => format!("{step} {unit}"),
            }
        });
        let clipped = match (values, stats) {
            (Some((lo, hi)), Some(stats)) if self.layer.1 > self.layer.0 => {
                clipped_text(stats.clipped(self.map_level(lo), self.map_level(hi)))
            }
            _ => NO_VALUE.to_string(),
        };
        let pixel = self.settings.plane().map_or(NO_VALUE.to_string(), |p| {
            let e = p.extent;
            pixel_text(e.width() / w as f64, e.height() / h as f64, world)
        });
        let levels = self.has_levels();
        Details {
            image_size: format!("{} × {} px", grouped(w), grouped(h)),
            pixel_size: pixel,
            file_size: file_size_text(bytes, compressed),
            level_step: levels.then_some(level_step),
            clipped: levels.then_some(clipped),
            range: values.map_or(NO_VALUE.to_string(), |(lo, hi)| range_text(lo, hi, unit)),
        }
    }

    /// The texture of the preview of `stats`: the levels of the image in
    /// gray, with the pixels below the values in the accent color and the
    /// pixels above them in the warning color. A float format shows the
    /// range of the layer. An image in colors shows the color of each level,
    /// with no lines and no hillshade.
    fn preview_texture(
        &mut self,
        ctx: &egui::Context,
        stats: &Arc<LevelStats>,
        plane: Plane,
    ) -> egui::TextureId {
        let content = self.settings.content;
        let format = self.settings.format;
        let (lo, hi) = match format.is_float() {
            true => self.layer,
            false => self.values(Some(stats)).unwrap_or(self.layer),
        };
        let (low, high) = (self.map_level(lo), self.map_level(hi));
        let key = PreviewKey {
            content,
            plane,
            stats: Arc::as_ptr(stats) as usize,
            format,
            low: low.to_bits(),
            high: high.to_bits(),
        };
        if let Some(preview) = &self.preview
            && preview.key == key
        {
            return preview.texture.id();
        }
        let max = format.max_level();
        let level = crate::globe::export::to_levels(self.layer, (lo, hi), max);
        let color = |l: f64| {
            if content == Content::Colors {
                let value = self.layer.0 + l / 65535.0 * (self.layer.1 - self.layer.0);
                let [r, g, b] = self.bands.color_at(value);
                return egui::Color32::from_rgb(r, g, b);
            }
            let gray = (f64::from(level(l)) / f64::from(max) * 255.0).round() as u8;
            if l < low.ceil() - 0.5 && !format.is_float() {
                CLIPPED_BELOW
            } else if l > high.floor() + 0.5 && !format.is_float() {
                CLIPPED_ABOVE
            } else {
                egui::Color32::from_gray(gray)
            }
        };
        let (size, pixels): ([usize; 2], Vec<egui::Color32>) = if plane.plain {
            let levels = stats.levels.iter();
            let pixels = levels.map(|&l| color(f64::from(l))).collect();
            ([stats.width, stats.height], pixels)
        } else {
            let aspect = plane.aspect();
            let width = PROJECTED_PREVIEW.0.min(PROJECTED_PREVIEW.1 * aspect);
            let side = |v: f64| (v.round() as usize).max(1);
            let (w, h) = (side(width), side(width / aspect));
            // One sample for each pixel of the preview.
            let warp = Warp::new(plane, (w, h), f64::INFINITY);
            let levels = warp.means(0..h, |dir| {
                let (lon, lat) = dir_to_lonlat(dir);
                stats.level_at(lon, lat)
            });
            let pixel = |l: f64| match l.is_nan() {
                true => egui::Color32::TRANSPARENT,
                false => color(l),
            };
            ([w, h], levels.into_iter().map(pixel).collect())
        };
        let image = egui::ColorImage::new(size, pixels);
        let texture = ctx.load_texture(CARD, image, egui::TextureOptions::LINEAR);
        let id = texture.id();
        self.preview = Some(Preview { key, texture });
        id
    }
}

/// The level stats of the bounds of the form, or `None` while they load.
fn stats_of(state: &mut AppState, form: &RasterExportForm) -> Option<Arc<LevelStats>> {
    let bounds = form.cover();
    let stats = state.export_stats.get(form.id, bounds, &state.globe);
    stats.filter(|s| s.bounds == bounds)
}

/// The picture that the GPU drew of an image in colors.
fn picture_of(state: &AppState, form: &RasterExportForm) -> Option<egui::TextureId> {
    let id = form.id;
    let picture = || state.export_preview.texture(id, &form.export());
    form.colors().then(picture).flatten()
}

/// The preview of the image: a box as wide as the form, with the picture
/// in the middle. The box is empty while the levels load.
fn preview(
    ui: &mut egui::Ui,
    form: &mut RasterExportForm,
    stats: Option<&Arc<LevelStats>>,
    picture: Option<egui::TextureId>,
    rounding: f32,
) {
    let width = ui.available_width();
    let aspect = form.aspect().max(0.01) as f32;
    let height = (width / aspect).clamp(PREVIEW_HEIGHT.0, PREVIEW_HEIGHT.1);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, PREVIEW));
    ui.painter().rect_filled(rect, rounding, theme::track());
    let Ok(plane) = form.settings.plane() else {
        return;
    };
    let flat = |form: &mut RasterExportForm| {
        stats.map(|stats| form.preview_texture(ui.ctx(), stats, plane))
    };
    let Some(texture) = picture.or_else(|| flat(form)) else {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
        return;
    };
    let fit = (rect.width() / aspect).min(rect.height());
    let size = vec2(fit * aspect, fit).min(rect.size());
    let place = Rect::from_center_size(rect.center(), size);
    let r = if size.x >= rect.width() - 0.5 && size.y >= rect.height() - 0.5 {
        rounding
    } else {
        rounding.min(6.0)
    };
    egui::Image::new((texture, size))
        .corner_radius(r)
        .paint_at(ui, place);
}

/// What the user did on the form in one frame.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Did {
    Nothing,
    Close,
    Export,
    Share,
}

/// Keeps the form open, closes it, or asks for the file of the export. A
/// close while the export runs stops the export.
fn finish(state: &mut AppState, mut form: RasterExportForm, did: Did, busy: bool) {
    match did {
        Did::Nothing => state.raster_export_form = Some(form),
        Did::Close => {
            if busy {
                state.actions.push(Action::CancelRasterExport);
            }
        }
        Did::Export | Did::Share => {
            form.error = None;
            state.to_share_sheet = did == Did::Share;
            state.layer_exports.insert(form.id, form.remembered());
            state.actions.push(Action::ExportRasterDialog(form.spec()));
            state.raster_export_form = Some(form);
        }
    }
}

/// Takes the bounds of the view in the first frame with a view.
fn take_view(state: &AppState, form: &mut RasterExportForm) {
    if !form.view_taken
        && let Some(view) = view_bounds(state)
    {
        form.set_view(view);
    }
}

/// The form in the iPad layout: a form sheet near the top of the screen,
/// over a clear layer that takes each touch. On a compact screen, the form
/// is a sheet with the height of the screen.
pub fn pad(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    let compact = rects.class == WidthClass::Compact;
    let bottom = if compact { rects.bands.bottom } else { 0.0 };
    let camera = state.pad.camera;
    sheet(
        ctx,
        state,
        controls,
        rects.screen,
        compact,
        bottom,
        |body| export_form::place(rects, camera, WIDTH, body),
    );
}

/// The form as a card over a clear layer that takes each touch on `screen`.
/// `place` gives the place and the corners of the card from the height of
/// its body. `compact`: the card is a sheet with the height of the screen,
/// and its rows end `bottom` points above the bottom of the card.
pub fn sheet(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    screen: Rect,
    compact: bool,
    bottom: f32,
    place: impl FnOnce(f32) -> (Rect, egui::CornerRadius),
) {
    let Some(mut form) = state.raster_export_form.take() else {
        return;
    };
    if state.doc.project.raster(form.id).is_none() {
        return;
    }
    take_view(state, &mut form);
    let busy = state.globe.exporting();
    let stats = stats_of(state, &form);
    let picture = picture_of(state, &form);
    // Each frame has the height of the rows of the frame before it.
    let body_id = egui::Id::new(CARD).with("body");
    let body = ctx.data(|d| d.get_temp::<f32>(body_id)).unwrap_or(720.0);
    let (rect, radius) = place(body);

    // The form covers each other control.
    controls.clear();
    let mut did = Did::Nothing;
    let mut stop = false;
    widgets::form_card(ctx, CARD, screen, rect, radius, compact, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let ready = form.can_export() && !busy;
        let share = state.share_button.then_some(SHARE);
        let bar = widgets::form_bar(ui, controls, TITLE, CANCEL, EXPORT, share, ready);
        if bar.cancel {
            did = Did::Close;
        } else if bar.action {
            did = Did::Export;
        } else if bar.share {
            did = Did::Share;
        }
        let out = egui::ScrollArea::vertical()
            .id_salt(CARD)
            .max_height(rect.height() - ROW - bottom)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let margin = egui::Margin::symmetric(BODY_PAD as i8, 0);
                egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(12.0);
                    preview(ui, &mut form, stats.as_ref(), picture, 12.0);
                    rows(ui, &mut form, controls, !busy);
                    if busy {
                        stop = progress(ui, state, controls);
                    } else if let Some(error) = form.problem().or(form.error.clone()) {
                        error_line(ui, &error);
                    } else if let Some(warning) = form.warning() {
                        error_line(ui, warning);
                    }
                    details_rows(ui, state, &form, stats.as_deref());
                    ui.add_space(BOTTOM);
                });
            });
        ctx.data_mut(|d| d.insert_temp(body_id, out.content_size.y));
    });
    if stop {
        state.actions.push(Action::CancelRasterExport);
    }
    finish(state, form, did, busy);
}

/// One sentence in the warning color, which wraps.
fn error_line(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    let text = egui::RichText::new(text)
        .font(theme::body())
        .color(theme::warn());
    ui.add(egui::Label::new(text).wrap());
    ui.add_space(4.0);
}

/// The row of the depth of a format family, if the family has a choice.
fn depth_choices(format: RasterFormat) -> Option<([&'static str; 2], [RasterFormat; 2])> {
    match format {
        RasterFormat::GeoTiff16 | RasterFormat::GeoTiff32 => Some((
            GEOTIFF_DEPTHS,
            [RasterFormat::GeoTiff16, RasterFormat::GeoTiff32],
        )),
        RasterFormat::Png16 | RasterFormat::Png8 => {
            Some((PNG_DEPTHS, [RasterFormat::Png16, RasterFormat::Png8]))
        }
        RasterFormat::Raw16 => None,
    }
}

/// The index of the family of a format in `FORMATS`.
fn family(format: RasterFormat) -> usize {
    match format {
        RasterFormat::GeoTiff16 | RasterFormat::GeoTiff32 => 0,
        RasterFormat::Png16 | RasterFormat::Png8 => 1,
        RasterFormat::Raw16 => 2,
    }
}

const FAMILIES: [RasterFormat; 3] = [
    RasterFormat::GeoTiff16,
    RasterFormat::Png16,
    RasterFormat::Raw16,
];

/// The control names of the choices of a group.
fn names<const N: usize>(group: &str, choices: [&str; N]) -> [String; N] {
    choices.map(|c| choice_name(group, c))
}

/// A segmented control as wide as the form, with the control names of
/// `group`.
fn segmented<const N: usize>(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    group: &str,
    choices: [&str; N],
    active: Option<usize>,
    enabled: bool,
) -> Option<usize> {
    let names = names(group, choices);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (field, _) = ui.allocate_exact_size(vec2(ui.available_width(), TOUCH), Sense::hover());
    widgets::segmented_named_at(ui, controls, field, &choices, &names, active, |_| enabled)
}

/// A text field of the form that is off while `enabled` is false.
fn field(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    name: &str,
    suffix: &str,
    text: &mut String,
    valid: bool,
    enabled: bool,
) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        let suffix = Some(suffix).filter(|s| !s.is_empty());
        widgets::text_field(ui, controls, name, name, suffix, text, valid).changed()
    })
    .inner
}

/// The rows of the form below the preview.
fn rows(ui: &mut egui::Ui, form: &mut RasterExportForm, controls: &mut Controls, enabled: bool) {
    widgets::form_label(ui, IMAGE);
    let active = CONTENT_MODES
        .iter()
        .position(|c| *c == form.settings.content);
    if let Some(index) = segmented(ui, controls, IMAGE, CONTENTS, active, enabled) {
        form.set_content(CONTENT_MODES[index]);
    }

    widgets::form_label(ui, FORMAT);
    let format = form.settings.format;
    let active = Some(family(format));
    let [geotiff, png, _] = FORMATS;
    let chosen = match form.colors() {
        true => segmented(ui, controls, FORMAT, [geotiff, png], active, enabled),
        false => segmented(ui, controls, FORMAT, FORMATS, active, enabled),
    };
    if let Some(index) = chosen {
        form.set_format(FAMILIES[index]);
    }
    if let Some((choices, formats)) = depth_choices(form.settings.format)
        && !form.colors()
    {
        let names = names(DEPTH, choices);
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let active = formats.iter().position(|f| *f == form.settings.format);
        ui.add_enabled_ui(enabled, |ui| {
            let row = widgets::choice_row_named(ui, controls, DEPTH, &choices, &names, active);
            if let Some(index) = row {
                form.set_format(formats[index]);
            }
        });
    }

    widgets::form_label(ui, REGION);
    let active = REGION_MODES.iter().position(|m| *m == form.settings.region);
    if let Some(index) = segmented(ui, controls, REGION, REGIONS, active, enabled) {
        form.set_region(REGION_MODES[index]);
    }
    if form.settings.region == RegionMode::Custom {
        let valid = form.custom_bounds().is_some_and(|b| b.check().is_ok());
        for (index, name) in [WEST, EAST, SOUTH, NORTH].into_iter().enumerate() {
            let mut text = form.sides[index].clone();
            if field(ui, controls, name, DEGREES, &mut text, valid, enabled) {
                form.set_side(index, &text);
            }
        }
    } else {
        widgets::detail_row(ui, BOUNDS, &bounds_text(&form.settings.bounds()));
    }

    ui.add_space(12.0);
    ui.add_enabled_ui(enabled, |ui| projection_rows(ui, form, controls));

    widgets::form_label(ui, SIZE);
    let size_ok = side(&form.width).is_some() && side(&form.height).is_some();
    let mut text = form.width.clone();
    if field(
        ui,
        controls,
        WIDTH_FIELD,
        PIXELS,
        &mut text,
        size_ok,
        enabled,
    ) {
        form.set_width(&text);
    }
    let mut text = form.height.clone();
    if field(
        ui,
        controls,
        HEIGHT_FIELD,
        PIXELS,
        &mut text,
        size_ok,
        enabled,
    ) {
        form.set_height(&text);
    }
    if !form.colors() {
        let mut keep = form.settings.keep_proportions;
        let name = KEEP_PROPORTIONS;
        if widgets::switch_row_enabled(ui, controls, name, name, &mut keep, enabled) {
            form.set_keep_proportions(keep);
        }
    }
    let mut text = form.scale.clone();
    let valid = number(&text).is_some_and(|p| p > 0.0);
    if field(ui, controls, SCALE, PERCENT, &mut text, valid, enabled) {
        form.set_scale(&text);
    }
    ui.add_space(6.0);
    let active = form.preset().unwrap_or(usize::MAX);
    ui.add_enabled_ui(enabled, |ui| {
        if let Some(index) = widgets::chips(ui, controls, &PRESETS, active) {
            form.set_preset(index);
        }
    });
    if form.colors() {
        let mut text = form.dpi.clone();
        let valid = dpi(&text).is_some();
        let name = RESOLUTION;
        if field(ui, controls, name, DOTS_PER_INCH, &mut text, valid, enabled) {
            form.set_dpi(&text);
        }
    }

    if form.has_levels() {
        widgets::form_label(ui, VALUES);
        let active = match form.settings.range {
            ValueRange::Layer => 0,
            ValueRange::Data => 1,
            ValueRange::Custom(..) => 2,
        };
        if let Some(index) = segmented(ui, controls, VALUES, RANGES, Some(active), enabled) {
            form.set_range_mode(index);
        }
        if let ValueRange::Custom(..) = form.settings.range {
            let valid = matches!(
                (number(&form.lowest), number(&form.highest)),
                (Some(lo), Some(hi)) if lo < hi
            );
            let unit = form.unit.clone();
            let mut text = form.lowest.clone();
            if field(ui, controls, LOWEST, &unit, &mut text, valid, enabled) {
                form.set_lowest(&text);
            }
            let mut text = form.highest.clone();
            if field(ui, controls, HIGHEST, &unit, &mut text, valid, enabled) {
                form.set_highest(&text);
            }
        }
    }

    widgets::form_label(ui, NAME);
    let ext = form.settings.format.ext();
    widgets::file_name_field(ui, controls, NAME, &mut form.name, ext, enabled);
}

/// The projection, the list of the projections, and the center of the
/// projection.
fn projection_rows(ui: &mut egui::Ui, form: &mut RasterExportForm, controls: &mut Controls) {
    let spec = form.settings.projection;
    if widgets::open_row(ui, controls, PROJECTION, spec.kind.name()).clicked() {
        form.kinds = !form.kinds;
    }
    if form.kinds {
        for kind in ProjectionKind::ALL {
            let (name, on) = (kind.name(), kind == spec.kind);
            if widgets::option_row(ui, controls, name, name, &[], on).clicked() {
                form.set_projection_kind(kind);
                form.kinds = false;
            }
        }
        return;
    }
    if let Some(spec) = spec_rows(ui, controls, spec, form.has_longitude()) {
        form.set_projection(spec);
    }
}

/// The Details section.
fn details_rows(
    ui: &mut egui::Ui,
    state: &AppState,
    form: &RasterExportForm,
    stats: Option<&LevelStats>,
) {
    let details = form.details(&state.doc.project.world, stats);
    widgets::form_label(ui, DETAILS);
    let custom = matches!(form.settings.range, ValueRange::Custom(..));
    if !custom && form.has_levels() {
        widgets::detail_row(ui, RANGE, &details.range);
    }
    widgets::detail_row(ui, IMAGE_SIZE, &details.image_size);
    widgets::detail_row(ui, PIXEL_SIZE, &details.pixel_size);
    widgets::detail_row(ui, FILE_SIZE, &details.file_size);
    if let Some(step) = &details.level_step {
        widgets::detail_row(ui, LEVEL_STEP, step);
    }
    if let Some(clipped) = &details.clipped {
        widgets::detail_row(ui, CLIPPED, clipped);
    }
}

/// The progress of the export that runs, and the button that stops it.
/// Returns true if the user stopped the export.
fn progress(ui: &mut egui::Ui, state: &AppState, controls: &mut Controls) -> bool {
    let text = state.globe.export_progress().unwrap_or_default();
    ui.add_space(14.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let at = pos2(line.left() + 2.0, line.center().y);
    ui.painter().text(
        at,
        Align2::LEFT_CENTER,
        text,
        theme::body(),
        theme::text_color(),
    );
    ui.add_space(8.0);
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter()
        .rect_filled(bar, theme::capsule(bar), theme::raise());
    let done = state.globe.export_fraction().unwrap_or(0.0).clamp(0.0, 1.0);
    let filled = Rect::from_min_size(bar.min, vec2(bar.width() * done, bar.height()));
    ui.painter()
        .rect_filled(filled, theme::capsule(bar), theme::accent());
    ui.add_space(12.0);
    widgets::button_row_in(ui, controls, CANCEL_EXPORT, true, theme::warn()).clicked()
}

/// A text field of the desktop form with the name `name`.
fn desktop_field(ui: &mut egui::Ui, name: &str, text: &mut String, width: f32) -> bool {
    let edit = egui::TextEdit::singleline(text)
        .id_salt((CARD, name))
        .desired_width(width);
    let resp = ui.add(edit);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, name));
    resp.changed()
}

/// Choices of the desktop form as selectable labels. Returns the choice
/// that the user made.
fn desktop_choices(
    ui: &mut egui::Ui,
    group: &str,
    choices: &[&str],
    active: Option<usize>,
) -> Option<usize> {
    let mut chosen = None;
    for (index, choice) in choices.iter().enumerate() {
        let resp = ui.selectable_label(active == Some(index), *choice);
        let name = choice_name(group, choice);
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, active == Some(index), &name)
        });
        if resp.clicked() {
            chosen = Some(index);
        }
    }
    chosen
}

/// The form in the plain desktop layout: a modal window.
pub fn desktop(ctx: &egui::Context, state: &mut AppState) {
    let Some(mut form) = state.raster_export_form.take() else {
        return;
    };
    if state.doc.project.raster(form.id).is_none() {
        return;
    }
    take_view(state, &mut form);
    let busy = state.globe.exporting();
    let stats = stats_of(state, &form);
    let picture = picture_of(state, &form);
    let mut did = Did::Nothing;
    let mut stop = false;
    let modal = egui::Modal::new(egui::Id::new(CARD)).show(ctx, |ui| {
        ui.set_width(WIDTH);
        ui.heading(TITLE);
        ui.add_space(6.0);
        preview(ui, &mut form, stats.as_ref(), picture, 6.0);
        ui.add_space(8.0);
        ui.add_enabled_ui(!busy, |ui| {
            egui::Grid::new((CARD, "grid"))
                .num_columns(2)
                .spacing([10.0, 8.0])
                .show(ui, |ui| desktop_rows(ui, &mut form));
        });
        ui.add_space(8.0);
        if busy {
            ui.label(state.globe.export_progress().unwrap_or_default());
            let done = state.globe.export_fraction().unwrap_or(0.0);
            ui.add(egui::ProgressBar::new(done));
            stop = ui.button(CANCEL_EXPORT).clicked();
        } else if let Some(error) = form.problem().or(form.error.clone()) {
            ui.colored_label(ui.visuals().warn_fg_color, error);
        } else if let Some(warning) = form.warning() {
            ui.colored_label(ui.visuals().warn_fg_color, warning);
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new(DETAILS).strong());
        let details = form.details(&state.doc.project.world, stats.as_deref());
        egui::Grid::new((CARD, "details"))
            .num_columns(2)
            .spacing([10.0, 4.0])
            .show(ui, |ui| {
                let custom = matches!(form.settings.range, ValueRange::Custom(..));
                let mut rows = Vec::new();
                if !custom && form.has_levels() {
                    rows.push((RANGE, details.range.clone()));
                }
                rows.push((IMAGE_SIZE, details.image_size.clone()));
                rows.push((PIXEL_SIZE, details.pixel_size.clone()));
                rows.push((FILE_SIZE, details.file_size.clone()));
                if let Some(step) = &details.level_step {
                    rows.push((LEVEL_STEP, step.clone()));
                }
                if let Some(clipped) = &details.clipped {
                    rows.push((CLIPPED, clipped.clone()));
                }
                for (label, value) in rows {
                    ui.label(label);
                    ui.weak(value);
                    ui.end_row();
                }
            });
        ui.add_space(8.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let ready = form.can_export() && !busy;
            if ui.add_enabled(ready, egui::Button::new(EXPORT)).clicked() {
                did = Did::Export;
            }
            if ui.button(CANCEL).clicked() {
                did = Did::Close;
            }
        });
    });
    if modal.should_close() && did == Did::Nothing {
        did = Did::Close;
    }
    if stop {
        state.actions.push(Action::CancelRasterExport);
    }
    finish(state, form, did, busy);
}

/// The rows of the form in the desktop layout, in a grid of two columns.
fn desktop_rows(ui: &mut egui::Ui, form: &mut RasterExportForm) {
    ui.label(IMAGE);
    ui.horizontal(|ui| {
        let content = form.settings.content;
        let active = CONTENT_MODES.iter().position(|c| *c == content);
        if let Some(index) = desktop_choices(ui, IMAGE, &CONTENTS, active) {
            form.set_content(CONTENT_MODES[index]);
        }
    });
    ui.end_row();

    ui.label(FORMAT);
    ui.horizontal(|ui| {
        let active = Some(family(form.settings.format));
        let formats = &FORMATS[..if form.colors() { 2 } else { 3 }];
        if let Some(index) = desktop_choices(ui, FORMAT, formats, active) {
            form.set_format(FAMILIES[index]);
        }
    });
    ui.end_row();

    if let Some((choices, formats)) = depth_choices(form.settings.format)
        && !form.colors()
    {
        ui.label(DEPTH);
        ui.horizontal(|ui| {
            let active = formats.iter().position(|f| *f == form.settings.format);
            if let Some(index) = desktop_choices(ui, DEPTH, &choices, active) {
                form.set_format(formats[index]);
            }
        });
        ui.end_row();
    }

    ui.label(REGION);
    ui.horizontal(|ui| {
        let active = REGION_MODES.iter().position(|m| *m == form.settings.region);
        if let Some(index) = desktop_choices(ui, REGION, &REGIONS, active) {
            form.set_region(REGION_MODES[index]);
        }
    });
    ui.end_row();
    if form.settings.region == RegionMode::Custom {
        ui.label("");
        ui.horizontal(|ui| {
            for (index, name) in [WEST, EAST, SOUTH, NORTH].into_iter().enumerate() {
                ui.label(name);
                let mut text = form.sides[index].clone();
                if desktop_field(ui, name, &mut text, 56.0) {
                    form.set_side(index, &text);
                }
                ui.label(DEGREES);
            }
        });
    } else {
        ui.label(BOUNDS);
        ui.weak(bounds_text(&form.settings.bounds()));
    }
    ui.end_row();

    desktop_projection(ui, form);

    ui.label(SIZE);
    ui.horizontal(|ui| {
        let mut text = form.width.clone();
        if desktop_field(ui, WIDTH_FIELD, &mut text, 64.0) {
            form.set_width(&text);
        }
        ui.label("×");
        let mut text = form.height.clone();
        if desktop_field(ui, HEIGHT_FIELD, &mut text, 64.0) {
            form.set_height(&text);
        }
        ui.label(PIXELS);
        if form.colors() {
            return;
        }
        let mut keep = form.settings.keep_proportions;
        if ui.checkbox(&mut keep, KEEP_PROPORTIONS).changed() {
            form.set_keep_proportions(keep);
        }
    });
    ui.end_row();

    ui.label(SCALE);
    ui.horizontal(|ui| {
        let mut text = form.scale.clone();
        if desktop_field(ui, SCALE, &mut text, 48.0) {
            form.set_scale(&text);
        }
        ui.label(PERCENT);
        let selected = form.preset().map_or("", |i| PRESETS[i]);
        egui::ComboBox::from_id_salt((CARD, PRESET))
            .selected_text(selected)
            .show_ui(ui, |ui| {
                for (index, preset) in PRESETS.iter().enumerate() {
                    let on = form.preset() == Some(index);
                    if ui.selectable_label(on, *preset).clicked() {
                        form.set_preset(index);
                    }
                }
            });
    });
    ui.end_row();

    if form.colors() {
        ui.label(RESOLUTION);
        ui.horizontal(|ui| {
            let mut text = form.dpi.clone();
            if desktop_field(ui, RESOLUTION, &mut text, 48.0) {
                form.set_dpi(&text);
            }
            ui.label(DOTS_PER_INCH);
        });
        ui.end_row();
    }

    if form.has_levels() {
        ui.label(VALUES);
        ui.horizontal(|ui| {
            let active = match form.settings.range {
                ValueRange::Layer => 0,
                ValueRange::Data => 1,
                ValueRange::Custom(..) => 2,
            };
            if let Some(index) = desktop_choices(ui, VALUES, &RANGES, Some(active)) {
                form.set_range_mode(index);
            }
        });
        ui.end_row();
        if let ValueRange::Custom(..) = form.settings.range {
            ui.label("");
            ui.horizontal(|ui| {
                let unit = form.unit.clone();
                ui.label(LOWEST);
                let mut text = form.lowest.clone();
                if desktop_field(ui, LOWEST, &mut text, 72.0) {
                    form.set_lowest(&text);
                }
                ui.label(&unit);
                ui.label(HIGHEST);
                let mut text = form.highest.clone();
                if desktop_field(ui, HIGHEST, &mut text, 72.0) {
                    form.set_highest(&text);
                }
                ui.label(&unit);
            });
            ui.end_row();
        }
    }

    ui.label(NAME);
    ui.horizontal(|ui| {
        let width = ui.available_width() - 40.0;
        desktop_field(ui, NAME, &mut form.name, width);
        ui.weak(format!(".{}", form.settings.format.ext()));
    });
    ui.end_row();
}

/// The projection and its center in the desktop layout.
fn desktop_projection(ui: &mut egui::Ui, form: &mut RasterExportForm) {
    let old = form.settings.projection;
    ui.label(PROJECTION);
    let combo = egui::ComboBox::from_id_salt((CARD, PROJECTION))
        .selected_text(old.kind.name())
        .show_ui(ui, |ui| {
            for kind in ProjectionKind::ALL {
                if ui.selectable_label(kind == old.kind, kind.name()).clicked() {
                    form.set_projection_kind(kind);
                }
            }
        });
    let name = || egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, PROJECTION);
    combo.response.widget_info(name);
    ui.end_row();
    let old = form.settings.projection;
    let mut spec = old;
    let oblique = old.azimuth.is_some();
    let mut degrees = |name: &str, shown: String, value: &mut f64| {
        ui.label(name);
        let typed = dock::field(ui, name, &shown);
        if let Some(v) = typed.as_deref().and_then(parse_degrees) {
            *value = v;
        }
        ui.end_row();
    };
    if form.has_longitude() || oblique {
        degrees(CENTER_LONGITUDE, center_lon(old.lon0), &mut spec.lon0);
    }
    if old.kind.has_origin_latitude() || oblique {
        degrees(CENTER_LATITUDE, center_lat(old.lat0), &mut spec.lat0);
    }
    if old.kind.is_conic() {
        degrees(FIRST_PARALLEL, center_lat(old.lat1), &mut spec.lat1);
        degrees(SECOND_PARALLEL, center_lat(old.lat2), &mut spec.lat2);
    }
    if let Some(azimuth) = &mut spec.azimuth {
        degrees(AZIMUTH, format!("{}°", short_number(*azimuth, 1)), azimuth);
    }
    if old.kind.can_tilt() {
        ui.label("");
        let mut on = oblique;
        if ui.checkbox(&mut on, OBLIQUE).changed() {
            spec.azimuth = on.then_some(atlas::OBLIQUE_AZIMUTH);
        }
        ui.end_row();
    }
    if spec != old {
        form.set_projection(spec);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A form of a layer with faces of 1,024 texels, so the native image of
    /// the world is 4,096 × 2,048.
    fn form() -> RasterExportForm {
        RasterExportForm::new(
            RasterId(1),
            LayerExportSettings::default(),
            1024,
            (-6000.0, 6000.0),
            "m",
            "Terra Height".to_string(),
        )
    }

    #[test]
    fn keep_proportions_sets_the_height_from_the_width() {
        let mut form = form();
        assert_eq!(
            (form.width.as_str(), form.height.as_str()),
            ("4096", "2048")
        );
        form.set_width("1000");
        assert_eq!(form.height, "500");
        assert_eq!(form.export().size, Some((1000, 500)));
        form.set_height("300");
        assert_eq!(form.width, "600");
        form.set_keep_proportions(false);
        form.set_width("700");
        assert_eq!(form.height, "300");
        assert_eq!(form.export().size, Some((700, 300)));
        form.set_keep_proportions(true);
        assert_eq!(form.height, "350");
    }

    #[test]
    fn the_scale_and_the_width_follow_each_other() {
        let mut form = form();
        assert_eq!(form.scale, "100");
        form.set_scale("50");
        assert_eq!(
            (form.width.as_str(), form.height.as_str()),
            ("2048", "1024")
        );
        form.set_width("1024");
        assert_eq!(form.scale, "25");
        form.set_scale("100");
        assert_eq!(form.export().size, None);
        // The native size is that of the bounds.
        form.set_region(RegionMode::Custom);
        form.set_side(1, "0");
        assert_eq!(
            (form.width.as_str(), form.height.as_str()),
            ("2048", "2048")
        );
        assert_eq!(form.scale, "100");
    }

    #[test]
    fn presets_set_the_width() {
        let mut form = form();
        form.set_keep_proportions(false);
        form.set_preset(3);
        assert!(form.settings.keep_proportions);
        assert_eq!((form.width.as_str(), form.height.as_str()), ("1024", "512"));
        assert_eq!(form.preset(), Some(3));
        form.set_preset(1);
        assert_eq!(
            (form.width.as_str(), form.height.as_str()),
            ("2048", "1024")
        );
        assert_eq!(form.settings.size, SizeMode::Scale(50.0));
        form.set_preset(0);
        assert_eq!(form.export().size, None);
        assert_eq!(form.preset(), Some(0));
    }

    #[test]
    fn a_float_format_keeps_the_range_of_the_form() {
        let mut form = form();
        form.set_range_mode(2);
        form.set_lowest("-10");
        form.set_highest("8000");
        form.set_format(RasterFormat::GeoTiff32);
        assert_eq!(form.export().range, ValueRange::Custom(-10.0, 8000.0));
        // An upside-down range does not block a float export.
        form.set_lowest("9000");
        assert!(form.can_export());
        form.set_format(RasterFormat::Png16);
        assert_eq!(form.problem().as_deref(), Some(RANGE_ERROR));
    }

    #[test]
    fn colors_have_square_pixels_and_no_levels() {
        let mut form = form();
        let world = World::default();
        form.set_format(RasterFormat::Raw16);
        form.set_keep_proportions(false);
        form.set_width("1000");
        form.set_content(Content::Colors);
        assert_eq!(form.settings.format, RasterFormat::Png16);
        assert_eq!((form.width.as_str(), form.height.as_str()), ("1000", "500"));
        let details = form.details(&world, None);
        assert_eq!((details.level_step, details.clipped), (None, None));
        // The resolution has a field in colors only.
        form.set_dpi("5");
        assert_eq!(form.problem().as_deref(), Some(RESOLUTION_ERROR));
        form.set_content(Content::Levels);
        assert!(form.can_export());
        form.set_content(Content::Colors);
        form.set_dpi("300");
        assert!(form.can_export());
        assert_eq!(form.export().dpi, 300);
    }

    #[test]
    fn the_size_follows_the_projection() {
        let mut form = form();
        // The full size stays the full size.
        form.set_content(Content::Colors);
        form.set_projection_kind(ProjectionKind::EqualEarth);
        assert_eq!((form.scale.as_str(), form.preset()), ("100", Some(0)));
        form.set_content(Content::Levels);
        form.set_projection_kind(ProjectionKind::Orthographic);
        assert_eq!(form.width, form.height);
        form.set_width("1000");
        form.set_projection_kind(ProjectionKind::EqualEarth);
        assert_eq!((form.width.as_str(), form.height.as_str()), ("1000", "487"));
        form.set_projection_kind(ProjectionKind::Equirectangular);
        assert_eq!((form.width.as_str(), form.height.as_str()), ("1000", "500"));
    }

    #[test]
    fn a_projection_of_a_region_has_its_center_in_the_region() {
        let mut form = form();
        form.set_projection_kind(ProjectionKind::AlbersEqualArea);
        form.set_region(RegionMode::Custom);
        for (index, text) in ["20", "60", "10", "40"].into_iter().enumerate() {
            form.set_side(index, text);
        }
        form.set_projection_kind(ProjectionKind::AlbersEqualArea);
        let spec = form.export().projection;
        assert_eq!((spec.lon0, spec.lat0), (40.0, 25.0));
        assert_eq!((spec.lat1, spec.lat2), (15.0, 35.0));
        assert!(form.can_export());
    }

    #[test]
    fn a_geotiff_in_an_oblique_projection_has_a_warning() {
        let mut form = form();
        form.set_projection_kind(ProjectionKind::EqualEarth);
        assert_eq!(form.warning(), None);
        let spec = ProjectionSpec {
            azimuth: Some(30.0),
            ..form.settings.projection
        };
        form.set_projection(spec);
        assert_eq!(form.warning(), Some(NO_PLACE));
        assert!(form.can_export());
        form.set_format(RasterFormat::Png16);
        assert_eq!(form.warning(), None);
    }

    #[test]
    fn custom_bounds_across_180_are_valid() {
        let mut form = form();
        form.set_region(RegionMode::Custom);
        for (index, text) in ["170", "-170", "-10", "10"].into_iter().enumerate() {
            form.set_side(index, text);
        }
        assert_eq!(form.problem(), None);
        let bounds = form.export().bounds;
        assert_eq!((bounds.west, bounds.east), (170.0, 190.0));
        assert_eq!(form.native(), (228, 228));
    }

    #[test]
    fn invalid_fields_block_the_export() {
        let mut form = form();
        assert!(form.can_export());
        form.set_width("0");
        assert_eq!(form.problem().as_deref(), Some(SIZE_ERROR));
        form.set_width("70000");
        assert_eq!(form.problem().as_deref(), Some(SIZE_ERROR));
        form.set_width("100");
        assert!(form.can_export());
        form.set_region(RegionMode::Custom);
        form.set_side(2, "20");
        form.set_side(3, "10");
        assert_eq!(
            form.problem().as_deref(),
            Some("South must be below north.")
        );
        form.set_side(3, "x");
        assert_eq!(form.problem().as_deref(), Some(NOT_A_NUMBER));
        form.set_side(3, "95");
        assert_eq!(
            form.problem().as_deref(),
            Some("Latitudes must be from \u{2212}90 to 90.")
        );
        form.set_side(3, "40");
        form.set_side(1, &form.sides[0].clone());
        assert_eq!(
            form.problem().as_deref(),
            Some("West and east must differ.")
        );
        form.set_region(RegionMode::World);
        form.name = " ".to_string();
        assert_eq!(form.problem().as_deref(), Some(NAME_ERROR));
    }

    #[test]
    fn the_file_size_text() {
        assert_eq!(file_size_text(64_000_000, false), "64 MB");
        assert_eq!(file_size_text(64_000_000, true), "Up to 64 MB");
        assert_eq!(file_size_text(1_500, false), "2 kB");
        assert_eq!(file_size_text(4_294_967_296, true), "Up to 4.3 GB");
        let mut form = form();
        form.set_format(RasterFormat::Raw16);
        let world = World::default();
        assert_eq!(form.details(&world, None).file_size, "17 MB");
    }

    #[test]
    fn the_pixel_size_text() {
        let world = World::default();
        let world_bounds = LonLatBounds::WORLD;
        assert_eq!(
            pixel_size_text(&world_bounds, (4096, 2048), &world),
            "about 9.8 km"
        );
        assert_eq!(
            pixel_size_text(&world_bounds, (4096, 4096), &world),
            "9.8 × 4.9 km"
        );
    }

    #[test]
    fn the_spec_has_the_extension_of_the_format() {
        let mut form = form();
        for (format, name) in [
            (RasterFormat::GeoTiff32, "Terra Height.tif"),
            (RasterFormat::Png8, "Terra Height.png"),
            (RasterFormat::Raw16, "Terra Height.r16"),
        ] {
            form.set_format(format);
            let spec = form.spec();
            assert_eq!(spec.name, name);
            assert_eq!(spec.export.format, format);
        }
    }

    #[test]
    fn the_default_name_has_the_world_and_the_layer() {
        let mut state = AppState::new(crate::document::Document::sample()).unwrap();
        state.headless = true;
        let id = state.add_height();
        state.doc.project.world.name = "Terra".to_string();
        let form = RasterExportForm::open(&state, id).unwrap();
        assert_eq!(form.name, "Terra Height");
        assert_eq!(form.file_name(), "Terra Height.tif");
        // A name like the default is not remembered.
        assert_eq!(form.remembered().name, None);
    }

    #[test]
    fn the_bounds_text() {
        let bounds = LonLatBounds::from_degrees(-10.0, 40.0, -20.0, 60.0);
        assert_eq!(bounds_text(&bounds), "10° W – 40° E, 20° S – 60° N");
        let across = LonLatBounds::from_degrees(170.0, -170.0, 0.0, 10.0);
        assert_eq!(bounds_text(&across), "170° E – 170° W, 0° – 10° N");
    }
}
