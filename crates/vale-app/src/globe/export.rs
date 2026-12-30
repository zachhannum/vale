//! The export of a raster layer to a GeoTIFF, PNG, or RAW file, on a worker
//! thread.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;

use vale_import::geotiff::{self, GeoTiff, GeoTiffError, Rows, Sample};
use vale_import::levels::{self, PngDepth, WriteError};
use vale_sphere::ProjectionSpec;
use vale_store::{Raster, World};
use vale_terrain::{EquirectGrid, Heightmap, LonLatBounds};

use super::export_plane::{Plane, Warp, WarpRows, equirectangular};
use super::import::file_name;

/// What an export wrote. The size is that of the image.
#[derive(Clone, Debug, PartialEq)]
pub struct Exported {
    /// The file name with its extension.
    pub name: String,
    pub path: PathBuf,
    pub width: usize,
    pub height: usize,
}

impl Exported {
    /// The text that tells the user what the export did.
    pub fn message(&self) -> String {
        let Exported {
            name,
            width,
            height,
            ..
        } = self;
        format!("Exported {name} ({width} × {height})")
    }
}

/// An export that did not make a file.
#[derive(Clone, Debug, PartialEq)]
pub enum ExportError {
    /// The user stopped the export. The text is the file name.
    Canceled(String),
    /// A text for the user.
    Failed(String),
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExportError::Canceled(name) => write!(f, "Canceled export of {name}"),
            ExportError::Failed(text) => f.write_str(text),
        }
    }
}

/// The result of an export.
pub type ExportResult = Result<Exported, ExportError>;

/// The largest width and height of an exported image.
pub const MAX_SIDE: usize = 65_536;

/// The file format of an exported image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RasterFormat {
    /// A GeoTIFF of 16-bit levels.
    #[default]
    GeoTiff16,
    /// A GeoTIFF of 32-bit floating-point values in the unit of the layer.
    GeoTiff32,
    /// A 16-bit grayscale PNG.
    Png16,
    /// An 8-bit grayscale PNG.
    Png8,
    /// Little-endian 16-bit levels with no header.
    Raw16,
}

impl RasterFormat {
    pub const ALL: [RasterFormat; 5] = [
        RasterFormat::GeoTiff16,
        RasterFormat::GeoTiff32,
        RasterFormat::Png16,
        RasterFormat::Png8,
        RasterFormat::Raw16,
    ];

    /// The extension of a new file, with no dot.
    pub fn ext(self) -> &'static str {
        match self {
            RasterFormat::GeoTiff16 | RasterFormat::GeoTiff32 => "tif",
            RasterFormat::Png16 | RasterFormat::Png8 => "png",
            RasterFormat::Raw16 => "r16",
        }
    }

    /// The name and the extensions of the filter of a file dialog.
    pub fn filter(self) -> (&'static str, &'static [&'static str]) {
        match self {
            RasterFormat::GeoTiff16 | RasterFormat::GeoTiff32 => ("GeoTIFF", &["tif", "tiff"]),
            RasterFormat::Png16 | RasterFormat::Png8 => ("PNG", &["png"]),
            RasterFormat::Raw16 => ("RAW", &["r16", "raw"]),
        }
    }

    /// The bits of one sample.
    pub fn bits(self) -> u8 {
        match self {
            RasterFormat::GeoTiff32 => 32,
            RasterFormat::Png8 => 8,
            _ => 16,
        }
    }

    pub fn bytes_per_pixel(self) -> usize {
        usize::from(self.bits() / 8)
    }

    /// The highest level of a sample. A float format has the same levels as
    /// a 16-bit format before the change to values.
    pub fn max_level(self) -> u16 {
        match self {
            RasterFormat::Png8 => 255,
            _ => 65535,
        }
    }

    /// True if the samples are values, not levels.
    pub fn is_float(self) -> bool {
        self == RasterFormat::GeoTiff32
    }

    /// True if the file holds the place of the image on the globe.
    pub fn georeferenced(self) -> bool {
        matches!(self, RasterFormat::GeoTiff16 | RasterFormat::GeoTiff32)
    }

    /// The format of a file name. The extension picks the family, and
    /// `bits` picks the format in the family. The default is 16 bits.
    pub fn from_path(path: &Path, bits: Option<u8>) -> Result<RasterFormat, String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let family = match ext.as_str() {
            "tif" | "tiff" => RasterFormat::GeoTiff16,
            "png" => RasterFormat::Png16,
            "r16" | "raw" => RasterFormat::Raw16,
            _ => {
                return Err(format!(
                    "{} is not a .tif, .tiff, .png, .r16, or .raw file",
                    file_name(path)
                ));
            }
        };
        match (family, bits.unwrap_or(16)) {
            (family, 16) => Ok(family),
            (RasterFormat::GeoTiff16, 32) => Ok(RasterFormat::GeoTiff32),
            (_, 32) => Err("32-bit export needs a .tif file".to_string()),
            (RasterFormat::Png16, 8) => Ok(RasterFormat::Png8),
            (_, 8) => Err("8-bit export needs a .png file".to_string()),
            (_, bits) => Err(format!("{bits} bits is not 8, 16, or 32")),
        }
    }
}

/// The values of the lowest and the highest level of an image.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ValueRange {
    /// The range of the layer.
    #[default]
    Layer,
    /// The range of the texels in the bounds.
    Data,
    /// The lowest and the highest value. A value outside the range gets the
    /// nearest end.
    Custom(f64, f64),
}

/// What the pixels of an exported image hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Content {
    /// The levels or the values of the layer.
    #[default]
    Levels,
    /// The colors that a map frame draws, with an alpha.
    Colors,
}

/// The least and the most dots per inch of an image in colors.
pub const DPI: (u32, u32) = (36, 1200);
/// The dots per inch of a new image in colors: two pixels in a point.
pub const DEFAULT_DPI: u32 = 144;

/// The content, the format, the size, the value range, the region, and the
/// projection of an exported image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RasterExport {
    pub content: Content,
    pub format: RasterFormat,
    /// The width and the height of the image. `None`: the size at which one
    /// pixel at the equator is one texel.
    pub size: Option<(usize, usize)>,
    pub range: ValueRange,
    pub bounds: LonLatBounds,
    pub projection: ProjectionSpec,
    /// The dots per inch of an image in colors. The widths of the lines and
    /// the sizes of the smoothing are in points.
    pub dpi: u32,
}

impl Default for RasterExport {
    fn default() -> Self {
        RasterExport {
            content: Content::default(),
            format: RasterFormat::default(),
            size: None,
            range: ValueRange::default(),
            bounds: LonLatBounds::WORLD,
            projection: equirectangular(),
            dpi: DEFAULT_DPI,
        }
    }
}

impl RasterExport {
    /// The place of the image in its projection.
    pub fn plane(&self) -> Result<Plane, &'static str> {
        Plane::new(self.projection, self.bounds)
    }

    /// The size of the image of a heightmap with `face_size` texels along
    /// one side of a face.
    pub fn size_for(&self, face_size: usize) -> (usize, usize) {
        let native = || self.plane().map_or((1, 1), |p| p.native_size(face_size));
        self.size.unwrap_or_else(native)
    }

    /// The error text if the options cannot make an image.
    pub fn check(&self) -> Result<(), String> {
        if let Some((width, height)) = self.size {
            let side = 1..=MAX_SIDE;
            if !side.contains(&width) || !side.contains(&height) {
                return Err(format!(
                    "the width and the height must be from 1 to {MAX_SIDE}"
                ));
            }
        }
        if !self.format.is_float()
            && let ValueRange::Custom(min, max) = self.range
            && !(min.is_finite() && max.is_finite() && min < max)
        {
            return Err("the lowest value must be below the highest value".to_string());
        }
        let plane = self.plane().map_err(|why| {
            // The texts of the bounds are sentences.
            let why = why.trim_end_matches('.');
            let mut chars = why.chars();
            let first = chars.next().map(|c| c.to_lowercase().to_string());
            first.unwrap_or_default() + chars.as_str()
        })?;
        if self.content == Content::Colors {
            if self.format == RasterFormat::Raw16 {
                return Err("an image in colors needs a .tif or .png file".to_string());
            }
            if !(DPI.0..=DPI.1).contains(&self.dpi) {
                let (least, most) = DPI;
                return Err(format!("the resolution must be from {least} to {most}"));
            }
            if let Some((width, height)) = self.size
                && !plane.fits((width, height))
            {
                let fit = plane.height_for(width);
                return Err(format!("the height of {width} pixels in colors is {fit}"));
            }
        }
        Ok(())
    }

    /// The values of level 0 and of the highest level of the image of
    /// `map`. `layer` is the value range of the levels of the map.
    pub fn values(&self, map: &Heightmap, layer: (f64, f64)) -> (f64, f64) {
        match self.range {
            ValueRange::Layer => layer,
            ValueRange::Data => {
                let cover = self.plane().map_or(self.bounds, |p| p.cover);
                data_values(map.level_range_in(&cover), layer)
            }
            ValueRange::Custom(min, max) => (min, max),
        }
    }
}

/// The values of the lowest and the highest level of a map. `layer` is the
/// value range of the levels. One level gives a range of 2 levels around it.
pub fn data_values((lo, hi): (u16, u16), layer: (f64, f64)) -> (f64, f64) {
    let value = |level: f64| layer.0 + level / 65535.0 * (layer.1 - layer.0);
    let (lo, hi) = (f64::from(lo), f64::from(hi));
    if lo < hi {
        (value(lo), value(hi))
    } else {
        (value(lo - 1.0), value(hi + 1.0))
    }
}

/// The source cells that cover each of `to` target cells, with the part of
/// the target cell that each one covers. The `from` source cells and the
/// target cells span the same length.
fn spans(from: usize, to: usize) -> Vec<Vec<(usize, f64)>> {
    let scale = from as f64 / to as f64;
    (0..to)
        .map(|i| {
            let (start, end) = (i as f64 * scale, (i + 1) as f64 * scale);
            let last = (end.ceil() as usize).min(from);
            (start.floor() as usize..last)
                .map(|k| {
                    let cover = end.min(k as f64 + 1.0) - start.max(k as f64);
                    (k, cover / scale)
                })
                .filter(|&(_, weight)| weight > 0.0)
                .collect()
        })
        .collect()
}

/// Makes the rows of the mean map levels of an image of `map` in `bounds`.
/// An image that is not larger than the native grid of the bounds in either
/// direction gets the mean of the pixels of the native grid that each pixel
/// covers. A larger image samples the heightmap at each pixel center.
pub fn level_rows(
    map: &Heightmap,
    (width, height): (usize, usize),
    bounds: LonLatBounds,
) -> impl Fn(usize, &mut [f64]) + Sync + '_ {
    let (native_w, native_h) = EquirectGrid::native_size(map.face_size(), bounds);
    let reduce = width <= native_w && height <= native_h;
    let grid = if reduce {
        EquirectGrid::of_bounds(native_w, native_h, bounds)
    } else {
        EquirectGrid::of_bounds(width, height, bounds)
    };
    let (columns, lines) = if reduce {
        (spans(grid.width(), width), spans(grid.height(), height))
    } else {
        (Vec::new(), Vec::new())
    };
    move |row: usize, out: &mut [f64]| {
        let mut source = vec![0u16; grid.width()];
        if !reduce {
            map.equirect_row(&grid, row, &mut source);
            for (out, &l) in out.iter_mut().zip(&source) {
                *out = f64::from(l);
            }
            return;
        }
        let mut sums = vec![0.0f64; grid.width()];
        for &(line, weight) in &lines[row] {
            map.equirect_row(&grid, line, &mut source);
            for (sum, &l) in sums.iter_mut().zip(&source) {
                *sum += weight * f64::from(l);
            }
        }
        for (out, cells) in out.iter_mut().zip(&columns) {
            *out = cells.iter().map(|&(k, w)| w * sums[k]).sum();
        }
    }
}

/// A map level to an output level from 0 to `max_level`. `from` and `to`
/// are the values of the lowest and the highest level of the map and of
/// the output.
pub fn to_levels(from: (f64, f64), to: (f64, f64), max_level: u16) -> impl Fn(f64) -> u16 {
    let max = f64::from(max_level);
    let scale = (from.1 - from.0) / (to.1 - to.0) * (max / 65535.0);
    let offset = (from.0 - to.0) / (to.1 - to.0) * max;
    move |level: f64| (level * scale + offset).round().clamp(0.0, max) as u16
}

/// A map level to a value, with `layer` the values of the lowest and the
/// highest level.
fn to_value(layer: (f64, f64)) -> impl Fn(f64) -> f32 {
    move |level: f64| (layer.0 + level / 65535.0 * (layer.1 - layer.0)) as f32
}

/// Writes the heightmap to a file in the format of `options`. Only a
/// GeoTIFF holds the place of the image. The call returns after the file
/// is complete. `progress` gets the count of the rows that are done, and
/// stops the write if it returns false. A stopped write removes the file.
///
/// With no raster record, the levels are in the default elevation range.
pub fn write_heightmap(
    map: &Heightmap,
    world: &World,
    raster: Option<&Raster>,
    options: &RasterExport,
    path: &Path,
    progress: &(dyn Fn(u32) -> bool + Sync),
) -> ExportResult {
    let name = file_name(path);
    options
        .check()
        .map_err(|why| ExportError::Failed(format!("Cannot export {name}: {why}")))?;
    let format = options.format;
    let (width, height) = options.size_for(map.face_size());
    if options.content == Content::Colors {
        let text = format!("Cannot export {name}: the colors need a GPU");
        return Err(ExportError::Failed(text));
    }
    let plane = (options.plane())
        .map_err(|why| ExportError::Failed(format!("Cannot export {name}: {why}")))?;
    let mut tags = GeoTiff::new(world, raster, width as u32, height as u32);
    let layer = (tags.value_min, tags.value_max);
    let mut range = options.values(map, layer);
    let source: Box<Means> = if plane.plain {
        Box::new(level_rows(map, (width, height), plane.cover))
    } else {
        let pixel = Plane::native_pixel(map.face_size());
        let warp = Warp::new(plane, (width, height), pixel);
        let rows = WarpRows::new(warp, |d| map.sample_bilinear(d), !format.georeferenced());
        Box::new(move |row, out| rows.row(row, out))
    };
    // In a projection, level 0 of a GeoTIFF is a pixel off the map, so the
    // values start at level 1.
    let nodata = !plane.plain && format == RasterFormat::GeoTiff16;
    if nodata {
        range.0 -= (range.1 - range.0) / 65534.0;
    }
    let least = u16::from(nodata);
    let level = to_levels(layer, range, format.max_level());
    let level_rows = |row: usize, out: &mut [u16]| {
        let mut means = vec![0.0; out.len()];
        source(row, &mut means);
        for (out, &mean) in out.iter_mut().zip(&means) {
            *out = match mean.is_nan() {
                true => 0,
                false => level(mean).max(least),
            };
        }
    };
    let value = to_value(layer);
    let value_rows = |row: usize, out: &mut [f32]| {
        let mut means = vec![0.0; out.len()];
        source(row, &mut means);
        for (out, &mean) in out.iter_mut().zip(&means) {
            *out = value(mean);
        }
    };
    place(&mut tags, &plane);
    if format.is_float() {
        tags.sample = Sample::Float32;
        tags.nodata = (!plane.plain).then_some("nan");
    } else {
        tags.nodata = nodata.then_some("0");
        (tags.value_min, tags.value_max) = range;
    }
    let canceled = || ExportError::Canceled(name.clone());
    let geotiff_error = |e: GeoTiffError| match e {
        GeoTiffError::Stopped => canceled(),
        e => ExportError::Failed(e.to_string()),
    };
    let level_error = |e: WriteError| match e {
        WriteError::Stopped => canceled(),
        e => ExportError::Failed(e.to_string()),
    };
    match format {
        RasterFormat::GeoTiff16 => {
            geotiff::write_file(path, &tags, Rows::Levels(&level_rows), progress)
                .map_err(geotiff_error)?;
        }
        RasterFormat::GeoTiff32 => {
            geotiff::write_file(path, &tags, Rows::Values(&value_rows), progress)
                .map_err(geotiff_error)?;
        }
        RasterFormat::Png16 | RasterFormat::Png8 => {
            let depth = match format {
                RasterFormat::Png8 => PngDepth::Eight,
                _ => PngDepth::Sixteen,
            };
            levels::write_png(path, width, height, depth, &level_rows, progress)
                .map_err(level_error)?;
        }
        RasterFormat::Raw16 => {
            levels::write_r16(path, width, height, &level_rows, progress).map_err(level_error)?;
        }
    }
    Ok(Exported {
        name,
        path: path.to_path_buf(),
        width,
        height,
    })
}

/// Fills a row of the mean levels of the pixels.
type Means<'a> = dyn Fn(usize, &mut [f64]) + Sync + 'a;

/// Gives a GeoTIFF the place of its image.
fn place(tags: &mut GeoTiff, plane: &Plane) {
    let (b, e) = (plane.cover, plane.extent.scale_from_origin(tags.radius_m));
    (tags.projection, tags.bounds) = match plane.plain {
        true => (None, [b.west, b.east, b.south, b.north]),
        false => (Some(plane.spec), [e.x0, e.x1, e.y0, e.y1]),
    };
}

/// Writes an image in colors. `next(j, out)` fills row j with the bytes of
/// its pixels, with no multiplication by the alpha. It gets each row one
/// time, in order, and it returns false to stop the write. See
/// `write_heightmap`.
pub fn write_colors(
    world: &World,
    options: &RasterExport,
    (width, height): (usize, usize),
    path: &Path,
    next: &mut dyn FnMut(usize, &mut [u8]) -> bool,
    progress: &(dyn Fn(u32) -> bool + Sync),
) -> ExportResult {
    let name = file_name(path);
    let failed = |why: String| ExportError::Failed(format!("Cannot export {name}: {why}"));
    options.check().map_err(failed)?;
    let plane = options.plane().map_err(|why| failed(why.to_string()))?;
    let canceled = || ExportError::Canceled(name.clone());
    if options.format.georeferenced() {
        let mut tags = GeoTiff::new(world, None, width as u32, height as u32);
        place(&mut tags, &plane.with_square_pixels((width, height)));
        geotiff::write_rgba_file(path, &tags, next, progress).map_err(|e| match e {
            GeoTiffError::Stopped => canceled(),
            e => ExportError::Failed(e.to_string()),
        })?;
    } else {
        levels::write_rgba_png(path, width, height, next, progress).map_err(|e| match e {
            WriteError::Stopped => canceled(),
            e => ExportError::Failed(e.to_string()),
        })?;
    }
    Ok(Exported {
        name,
        path: path.to_path_buf(),
        width,
        height,
    })
}

/// An export that runs on a worker thread. A dropped job stops its export.
pub(super) struct Job {
    pub name: String,
    rx: mpsc::Receiver<ExportResult>,
    /// The count of the rows that the file holds.
    rows: Arc<AtomicU32>,
    /// The count of the rows of the image.
    height: u32,
    /// True after a cancel.
    cancel: Arc<AtomicBool>,
}

impl Job {
    /// Starts the worker. `map` is a snapshot, so a later edit of the
    /// heightmap does not change the file.
    pub fn start(
        map: Heightmap,
        world: World,
        raster: Option<Raster>,
        options: RasterExport,
        path: PathBuf,
    ) -> Job {
        let height = options.size_for(map.face_size()).1 as u32;
        Job::spawn(&path.clone(), height, move |progress| {
            write_heightmap(&map, &world, raster.as_ref(), &options, &path, progress)
        })
    }

    /// Starts a worker that runs `write` for a file of `height` rows. `write`
    /// gives its count of rows to the function that it gets, and it stops if
    /// that returns false.
    pub fn spawn(
        path: &Path,
        height: u32,
        write: impl FnOnce(&(dyn Fn(u32) -> bool + Sync)) -> ExportResult + Send + 'static,
    ) -> Job {
        let name = file_name(path);
        let rows = Arc::new(AtomicU32::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel(1);
        let (done, stop) = (rows.clone(), cancel.clone());
        let run = move || {
            let progress = |rows: u32| {
                done.store(rows, Ordering::Relaxed);
                !stop.load(Ordering::Relaxed)
            };
            let _ = tx.send(write(&progress));
        };
        let spawned = std::thread::Builder::new()
            .name("vale-export".to_string())
            .spawn(run);
        // With no thread, the channel has no sender, and the job fails.
        drop(spawned);
        Job {
            name,
            rx,
            rows,
            height,
            cancel,
        }
    }

    /// Stops the export at the next row. The worker removes the file.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// The share of the rows that the file holds, from 0 to 1.
    pub fn fraction(&self) -> f32 {
        let rows = self.rows.load(Ordering::Relaxed);
        (rows as f32 / self.height.max(1) as f32).min(1.0)
    }

    /// The text that tells the user how far the export is.
    pub fn progress(&self) -> String {
        let rows = u64::from(self.rows.load(Ordering::Relaxed));
        let percent = (rows * 100 / u64::from(self.height.max(1))).min(100);
        format!("Exporting {}: {percent}%", self.name)
    }

    /// The result of the worker, or `None` while the worker runs. `block`:
    /// waits for the result.
    pub fn result(&mut self, block: bool) -> Option<ExportResult> {
        let stopped = || {
            let text = format!("Cannot export {}: export stopped", self.name);
            Err(ExportError::Failed(text))
        };
        if block {
            return Some(self.rx.recv().unwrap_or_else(|_| stopped()));
        }
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(stopped()),
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use vale_sphere::ProjectionKind;

    #[test]
    fn the_spans_of_a_reduction_cover_each_source_cell_once() {
        for (from, to) in [(8, 4), (10, 3), (7, 7), (256, 100)] {
            let spans = spans(from, to);
            assert_eq!(spans.len(), to);
            let mut cover = vec![0.0; from];
            for cells in &spans {
                let sum: f64 = cells.iter().map(|&(_, w)| w).sum();
                assert!((sum - 1.0).abs() < 1e-9, "{from} to {to}: {sum}");
                for &(k, w) in cells {
                    cover[k] += w * from as f64 / to as f64;
                }
            }
            assert!(cover.iter().all(|c| (c - 1.0).abs() < 1e-9), "{cover:?}");
        }
    }

    #[test]
    fn a_reduced_image_has_the_mean_of_the_full_image() {
        let map = Heightmap::new(8, 1000);
        let region = LonLatBounds::from_degrees(-30.0, 60.0, -10.0, 50.0);
        for bounds in [LonLatBounds::WORLD, region] {
            let rows = level_rows(&map, (5, 3), bounds);
            let mut out = [0.0; 5];
            for row in 0..3 {
                rows(row, &mut out);
                assert!(out.iter().all(|&l| (l - 1000.0).abs() < 1e-9), "{out:?}");
            }
        }
    }

    #[test]
    fn a_range_maps_each_value_to_its_level_and_clamps_the_rest() {
        let layer = (-6000.0, 6000.0);
        // Level 0 of the map is -6000 m: below the range of the image.
        let level = to_levels(layer, (-10.0, 8000.0), 65535);
        assert_eq!(level(0.0), 0);

        // 32768 is just above 0 m in -6000 to 6000.
        let value: f64 = -6000.0 + 32768.0 / 65535.0 * 12000.0;
        let expected = ((value + 10.0_f64) / 8010.0 * 65535.0).round() as u16;
        assert_eq!(level(32768.0), expected);

        // Level 65,535 of the map is 6000 m: above the range of the image.
        let level = to_levels(layer, (-10.0, 5000.0), 65535);
        assert_eq!(level(65535.0), 65535);

        // The range of the layer keeps each level.
        let same = to_levels(layer, layer, 65535);
        assert!((0..=65535u16).all(|l| same(f64::from(l)) == l));
    }

    #[test]
    fn eight_bit_levels_span_the_range() {
        let layer = (-6000.0, 6000.0);
        let level = to_levels(layer, (0.0, 6000.0), 255);
        let of_value = |value: f64| level((value + 6000.0) / 12000.0 * 65535.0);
        assert_eq!(of_value(-100.0), 0);
        assert_eq!(of_value(0.0), 0);
        assert_eq!(of_value(3000.0), 128);
        assert_eq!(of_value(6000.0), 255);
        assert_eq!(level(65535.0), 255);
    }

    #[test]
    fn float_values_are_in_the_unit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.tif");
        let map = Heightmap::new(4, 32768);
        let options = RasterExport {
            format: RasterFormat::GeoTiff32,
            // A float export ignores the range.
            range: ValueRange::Custom(5.0, 5.0),
            ..RasterExport::default()
        };
        let world = World::default();
        let done = write_heightmap(&map, &world, None, &options, &path, &|_| true).unwrap();
        assert_eq!((done.width, done.height), (16, 8));
        let file = std::fs::File::open(&path).unwrap();
        let mut decoder = tiff::decoder::Decoder::new(file).unwrap();
        let tiff::decoder::DecodingResult::F32(values) = decoder.read_image().unwrap() else {
            panic!("the samples are not 32-bit floats");
        };
        let expected = (-6000.0 + 32768.0 / 65535.0 * 12000.0) as f32;
        assert_eq!(values.len(), 16 * 8);
        assert!(values.iter().all(|&v| v == expected), "{expected}");
    }

    /// The samples of an export of `map` in `kind`.
    fn projected(
        map: &Heightmap,
        kind: ProjectionKind,
        format: RasterFormat,
    ) -> (Exported, tiff::decoder::DecodingResult) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.tif");
        let options = RasterExport {
            format,
            projection: ProjectionSpec::new(kind, 0.0, 0.0),
            ..RasterExport::default()
        };
        let world = World::default();
        let done = write_heightmap(map, &world, None, &options, &path, &|_| true).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let mut decoder = tiff::decoder::Decoder::new(file).unwrap();
        (done, decoder.read_image().unwrap())
    }

    #[test]
    fn an_image_in_a_projection_has_the_levels_of_its_places() {
        // The north is high, and the south is low.
        let n = 64;
        let mut map = Heightmap::new(n, 10_000);
        for face in 0..6 {
            for (x, y) in (0..n).flat_map(|y| (0..n).map(move |x| (x, y))) {
                if map.texel_dir(face, x, y)[2] > 0.0 {
                    map.set(face, x, y, 50_000);
                }
            }
        }
        let kind = ProjectionKind::EqualEarth;
        let (done, samples) = projected(&map, kind, RasterFormat::GeoTiff32);
        let tiff::decoder::DecodingResult::F32(values) = samples else {
            panic!("the samples are not 32-bit floats");
        };
        let (w, h) = (done.width, done.height);
        assert_eq!(values.len(), w * h);
        let value = |level: f64| (-6000.0 + level / 65535.0 * 12000.0) as f32;
        assert!(values[0].is_nan(), "the corner is off the map");
        assert!((values[h / 4 * w + w / 2] - value(50_000.0)).abs() < 0.01);
        assert!((values[h * 3 / 4 * w + w / 2] - value(10_000.0)).abs() < 0.01);

        let (_, samples) = projected(&map, kind, RasterFormat::GeoTiff16);
        let tiff::decoder::DecodingResult::U16(levels) = samples else {
            panic!("the samples are not 16-bit levels");
        };
        assert_eq!(levels[0], 0, "level 0 is a pixel off the map");
        assert!(levels[h / 4 * w + w / 2].abs_diff(50_000) <= 1);
        assert!(levels[h * 3 / 4 * w + w / 2].abs_diff(10_000) <= 1);

        // The lowest level of the layer is not level 0.
        let (_, samples) = projected(&Heightmap::new(8, 0), kind, RasterFormat::GeoTiff16);
        let tiff::decoder::DecodingResult::U16(levels) = samples else {
            panic!("the samples are not 16-bit levels");
        };
        assert_eq!(levels.iter().max(), Some(&1));
    }

    #[test]
    fn an_image_in_colors_needs_the_proportions_of_its_region() {
        let colors = RasterExport {
            content: Content::Colors,
            format: RasterFormat::Png8,
            ..RasterExport::default()
        };
        let size = |w, h| RasterExport {
            size: Some((w, h)),
            ..colors
        };
        assert!(colors.check().is_ok());
        assert!(size(1000, 500).check().is_ok());
        assert!(size(1000, 700).check().is_err());
        let raw = RasterExport {
            format: RasterFormat::Raw16,
            ..colors
        };
        assert!(raw.check().is_err());
        assert!(RasterExport { dpi: 5, ..colors }.check().is_err());
    }

    #[test]
    fn the_data_range_is_the_range_of_the_texels_in_the_bounds() {
        let n = 16;
        let mut map = Heightmap::new(n, 1000);
        for face in 0..6 {
            for (x, y) in (0..n).flat_map(|y| (0..n).map(move |x| (x, y))) {
                if map.texel_dir(face, x, y)[2] > 0.95 {
                    map.set(face, x, y, 5000);
                }
            }
        }
        let layer = (0.0, 65535.0);
        let data = |bounds| RasterExport {
            range: ValueRange::Data,
            bounds,
            ..RasterExport::default()
        };
        let near = |(a, b): (f64, f64), (c, d): (f64, f64)| {
            assert!((a - c).abs() < 1e-9 && (b - d).abs() < 1e-9, "{a} {b}");
        };
        let north = LonLatBounds::from_degrees(-180.0, 180.0, 60.0, 90.0);
        near(data(north).values(&map, layer), (1000.0, 5000.0));
        // One level widens to a range of 2 levels.
        let south = LonLatBounds::from_degrees(-180.0, 180.0, -90.0, 0.0);
        near(data(south).values(&map, layer), (999.0, 1001.0));
        assert_eq!(
            data(LonLatBounds::WORLD).values(&map, (-6000.0, 6000.0)),
            data_values((1000, 5000), (-6000.0, 6000.0))
        );
        let custom = RasterExport {
            range: ValueRange::Custom(-1.0, 1.0),
            ..RasterExport::default()
        };
        assert_eq!(custom.values(&map, layer), (-1.0, 1.0));
        assert_eq!(RasterExport::default().values(&map, layer), layer);
    }

    #[test]
    fn the_native_size_of_a_region_follows_its_span() {
        let world = RasterExport::default();
        assert_eq!(world.size_for(64), (256, 128));
        let region = RasterExport {
            bounds: LonLatBounds::from_degrees(0.0, 90.0, 0.0, 45.0),
            ..RasterExport::default()
        };
        assert_eq!(region.size_for(64), (64, 32));
        // Across longitude 180.
        let across = RasterExport {
            bounds: LonLatBounds::from_degrees(170.0, -170.0, -10.0, 10.0),
            ..RasterExport::default()
        };
        assert_eq!(across.size_for(360), (80, 80));
        let sized = RasterExport {
            size: Some((10, 7)),
            ..region
        };
        assert_eq!(sized.size_for(64), (10, 7));
    }

    #[test]
    fn a_canceled_job_gives_canceled_and_removes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let map = Heightmap::new(8, 1000);
        let world = World::default();
        for format in RasterFormat::ALL {
            let path = dir.path().join(format!("c.{}", format.ext()));
            let options = RasterExport {
                format,
                size: Some((64, 400)),
                ..RasterExport::default()
            };
            let stop = |rows: u32| rows < 3;
            let result = write_heightmap(&map, &world, None, &options, &path, &stop);
            assert_eq!(
                result,
                Err(ExportError::Canceled("c.".to_string() + format.ext()))
            );
            assert!(!path.exists(), "{format:?}");
        }

        let path = dir.path().join("big.png");
        let options = RasterExport {
            format: RasterFormat::Png16,
            size: Some((8192, 4096)),
            ..RasterExport::default()
        };
        let mut job = Job::start(map, world, None, options, path.clone());
        job.cancel();
        let result = job.result(true).unwrap();
        assert_eq!(result, Err(ExportError::Canceled("big.png".to_string())));
        assert_eq!(
            result.unwrap_err().to_string(),
            "Canceled export of big.png"
        );
        assert!(job.fraction() < 1.0);
        assert!(!path.exists());
    }

    #[test]
    fn options_outside_the_limits_give_an_error() {
        let size = |size| RasterExport {
            size: Some(size),
            ..RasterExport::default()
        };
        assert!(size((2000, 1000)).check().is_ok());
        assert!(size((0, 1000)).check().is_err());
        assert!(size((MAX_SIDE + 1, 10)).check().is_err());
        let range = |min, max| RasterExport {
            range: ValueRange::Custom(min, max),
            ..RasterExport::default()
        };
        assert!(range(-10.0, 8000.0).check().is_ok());
        assert!(range(8000.0, -10.0).check().is_err());
        assert!(range(5.0, 5.0).check().is_err());
        assert!(range(f64::NAN, 5.0).check().is_err());
        let float = RasterExport {
            format: RasterFormat::GeoTiff32,
            ..range(5.0, 5.0)
        };
        assert!(float.check().is_ok());
        let bounds = |west, east, south, north| RasterExport {
            bounds: LonLatBounds::from_degrees(west, east, south, north),
            ..RasterExport::default()
        };
        assert!(bounds(-20.0, 40.0, -10.0, 30.0).check().is_ok());
        assert_eq!(
            bounds(-20.0, 40.0, 30.0, -10.0).check(),
            Err("south must be below north".to_string())
        );
        assert!(bounds(-20.0, 40.0, -100.0, 30.0).check().is_err());
        assert!(bounds(10.0, 10.0, -10.0, 30.0).check().is_err());
    }

    #[test]
    fn the_extension_and_the_bits_give_the_format() {
        let format = |name: &str, bits| RasterFormat::from_path(Path::new(name), bits);
        assert_eq!(format("a.tif", None), Ok(RasterFormat::GeoTiff16));
        assert_eq!(format("a.TIFF", Some(32)), Ok(RasterFormat::GeoTiff32));
        assert_eq!(format("a.png", None), Ok(RasterFormat::Png16));
        assert_eq!(format("a.png", Some(8)), Ok(RasterFormat::Png8));
        assert_eq!(format("a.r16", Some(16)), Ok(RasterFormat::Raw16));
        assert_eq!(format("a.raw", None), Ok(RasterFormat::Raw16));
        let needs_tif = Err("32-bit export needs a .tif file".to_string());
        assert_eq!(format("a.png", Some(32)), needs_tif);
        assert_eq!(format("a.raw", Some(32)), needs_tif);
        let needs_png = Err("8-bit export needs a .png file".to_string());
        assert_eq!(format("a.tif", Some(8)), needs_png);
        assert_eq!(format("a.r16", Some(8)), needs_png);
        assert!(format("a.jpg", None).is_err());
        assert!(format("a", None).is_err());
        assert!(format("a.tif", Some(12)).is_err());
        for f in RasterFormat::ALL {
            let name = format!("a.{}", f.ext());
            assert_eq!(format(&name, Some(f.bits())), Ok(f));
            assert!(f.filter().1.contains(&f.ext()));
            assert_eq!(f.bytes_per_pixel() * 8, usize::from(f.bits()));
        }
    }
}
