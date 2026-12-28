//! GeoTIFF export of a raster layer.

use std::fmt;
use std::fs::{self, File};
use std::io::{BufWriter, Seek, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::thread;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use tiff::encoder::{TiffEncoder, TiffKind};
use tiff::tags::Tag;
use vale_sphere::{ProjectionKind, ProjectionSpec};

/// The number of rows in one strip of the file.
pub const ROWS_PER_STRIP: u32 = 16;

/// The tag of the GDAL metadata, which holds the offset, the scale, and the unit.
const GDAL_METADATA: Tag = Tag::Unknown(42112);

/// The tag of the sample that stands for no data, as text.
const GDAL_NODATA: Tag = Tag::Unknown(42113);

/// The CRS name of a world with an empty name.
const FALLBACK_NAME: &str = "World";

/// A GeoTIFF export failure.
#[derive(Debug)]
pub enum GeoTiffError {
    Io {
        path: PathBuf,
        message: String,
    },
    Write {
        message: String,
    },
    Empty,
    TooLarge,
    /// The progress callback stopped the write.
    Stopped,
}

impl fmt::Display for GeoTiffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GeoTiffError::Io { path, message } => {
                write!(f, "cannot write {}: {message}", path.display())
            }
            GeoTiffError::Write { message } => write!(f, "cannot write the GeoTIFF: {message}"),
            GeoTiffError::Empty => write!(f, "the image has no pixels"),
            GeoTiffError::TooLarge => {
                write!(f, "the file is larger than 4 GB, the limit of a TIFF file")
            }
            GeoTiffError::Stopped => write!(f, "the export stopped"),
        }
    }
}

impl std::error::Error for GeoTiffError {}

impl From<tiff::TiffError> for GeoTiffError {
    fn from(e: tiff::TiffError) -> Self {
        GeoTiffError::Write {
            message: e.to_string(),
        }
    }
}

impl From<std::io::Error> for GeoTiffError {
    fn from(e: std::io::Error) -> Self {
        GeoTiffError::Write {
            message: e.to_string(),
        }
    }
}

/// The type of the samples of a GeoTIFF.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sample {
    /// 16-bit levels, with an offset and a scale to the values.
    #[default]
    Level16,
    /// 32-bit floating-point values.
    Float32,
    /// 8-bit red, green, blue, and alpha. The colors are not multiplied by
    /// the alpha.
    Rgba8,
}

/// The source of the rows of a GeoTIFF. The variant must match [`GeoTiff::sample`].
///
/// `f(j, out)` fills row j. Row 0 is the north edge.
#[derive(Clone, Copy)]
pub enum Rows<'a> {
    Levels(&'a (dyn Fn(usize, &mut [u16]) + Sync)),
    Values(&'a (dyn Fn(usize, &mut [f32]) + Sync)),
}

impl Rows<'_> {
    fn sample(&self) -> Sample {
        match self {
            Rows::Levels(_) => Sample::Level16,
            Rows::Values(_) => Sample::Float32,
        }
    }
}

impl Sample {
    fn bytes(self) -> u64 {
        match self {
            Sample::Level16 => 2,
            Sample::Float32 | Sample::Rgba8 => 4,
        }
    }
}

/// True if a GeoTIFF can describe the projection. It cannot describe an
/// oblique aspect.
pub fn describes(spec: &ProjectionSpec) -> bool {
    spec.normalized().azimuth.is_none()
}

/// The size and the tags of an image.
#[derive(Clone, Debug, PartialEq)]
pub struct GeoTiff {
    pub width: u32,
    pub height: u32,
    /// The projection of the image. `None`: longitude and latitude.
    pub projection: Option<ProjectionSpec>,
    /// West, east, south, and north edges, in degrees, or in meters with a
    /// projection. East can be past 180 degrees.
    pub bounds: [f64; 4],
    /// The text of the sample that stands for no data.
    pub nodata: Option<&'static str>,
    pub sample: Sample,
    /// The name of the CRS, the datum, and the sphere.
    pub crs_name: String,
    /// The radius of the sphere, in meters.
    pub radius_m: f64,
    /// The value of level 0.
    pub value_min: f64,
    /// The value of level 65,535.
    pub value_max: f64,
    /// The unit of the values, for example `m`.
    pub unit: String,
}

impl GeoTiff {
    /// The full world, with 16-bit levels. With no raster record: -6000, 6000, "m".
    pub fn new(
        world: &vale_store::World,
        raster: Option<&vale_store::Raster>,
        width: u32,
        height: u32,
    ) -> GeoTiff {
        let (value_min, value_max, unit) = match raster {
            Some(r) => (r.value_min, r.value_max, r.unit.clone()),
            None => (-6000.0, 6000.0, "m".to_string()),
        };
        GeoTiff {
            width,
            height,
            projection: None,
            bounds: [-180.0, 180.0, -90.0, 90.0],
            nodata: None,
            sample: Sample::Level16,
            crs_name: world.name.clone(),
            radius_m: world.radius_km * 1000.0,
            value_min,
            value_max,
            unit,
        }
    }

    /// The CRS name in the form that the ASCII tag can hold.
    fn ascii_name(&self) -> String {
        if self.crs_name.is_empty() {
            return FALLBACK_NAME.to_string();
        }
        self.crs_name
            .chars()
            .map(|c| {
                if c.is_ascii() && c != '|' && c != '\0' {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    }

    /// The ASCII parameters, the key directory, and the numbers of the CRS.
    /// `None`: a GeoTIFF cannot describe the projection.
    fn geo_keys(&self) -> Option<(String, Vec<u16>, Vec<f64>)> {
        let mut doubles = vec![self.radius_m, self.radius_m, 0.0];
        let spec = match &self.projection {
            Some(spec) if !describes(spec) => return None,
            Some(spec) => Some(spec.normalized()),
            None => None,
        };
        let name = self.ascii_name();
        let citation = format!("{name}|");
        let geog =
            format!("GCS Name = {name}|Datum = {name}|Ellipsoid = {name}|Primem = Greenwich|");
        // A world name is short, so the lengths fit in 16 bits.
        let a = citation.len() as u16;
        let b = geog.len() as u16;
        #[rustfmt::skip]
        let mut keys = vec![
            1, 1, 0, 11,
            1024, 0, 1, 2, // The model is geographic.
            1025, 0, 1, 1, // A pixel is an area.
            1026, 34737, a, 0, // The citation.
            2048, 0, 1, 32767, // The CRS is user-defined.
            2049, 34737, b, a, // The names of the CRS parts.
            2050, 0, 1, 32767, // The datum is user-defined.
            2054, 0, 1, 9102, // The angular unit is the degree.
            2056, 0, 1, 32767, // The ellipsoid is user-defined.
            2057, 34736, 1, 0, // The semi-major axis.
            2058, 34736, 1, 1, // The semi-minor axis.
            2061, 34736, 1, 2, // The longitude of the prime meridian.
        ];
        let mut ascii = citation + &geog;
        if let Some(spec) = spec {
            match projected_keys(&spec) {
                Some((method, numbers)) => {
                    keys[7] = 1; // The model is projected.
                    keys.extend([3072, 0, 1, USER_DEFINED]);
                    keys.extend([3074, 0, 1, USER_DEFINED]);
                    keys.extend([3075, 0, 1, method]);
                    keys.extend([3076, 0, 1, 9001]); // The unit is the meter.
                    for (key, number) in numbers {
                        keys.extend([key, 34736, 1, doubles.len() as u16]);
                        doubles.push(number);
                    }
                }
                None => {
                    // GDAL and ArcGIS read the projection from this text, if
                    // the model is user-defined and the names are not there.
                    let text = format!("{}|", esri_text(&spec, &name, self.radius_m));
                    keys[7] = USER_DEFINED;
                    keys.drain(20..24);
                    keys.extend([3073, 34737, text.len() as u16, ascii.len() as u16]);
                    keys.extend([3076, 0, 1, 9001]);
                    ascii += &text;
                }
            }
            keys[3] = (keys.len() / 4 - 1) as u16;
        }
        Some((ascii, keys, doubles))
    }

    /// The GDAL metadata. For levels, a level times the scale plus the offset is a value.
    fn metadata(&self) -> String {
        let mut xml = String::from("<GDALMetadata>\n");
        if self.sample == Sample::Level16 {
            let scale = (self.value_max - self.value_min) / 65535.0;
            xml += &format!(
                "  <Item name=\"OFFSET\" sample=\"0\" role=\"offset\">{}</Item>\n",
                self.value_min
            );
            xml += &format!("  <Item name=\"SCALE\" sample=\"0\" role=\"scale\">{scale}</Item>\n");
        }
        if !self.unit.is_empty() {
            xml += &format!(
                "  <Item name=\"UNITTYPE\" sample=\"0\" role=\"unittype\">{}</Item>\n",
                escape_xml(&self.unit)
            );
        }
        xml += "</GDALMetadata>\n";
        xml
    }
}

/// The value of a GeoTIFF key for a part that other keys describe.
const USER_DEFINED: u16 = 32767;

/// The method of a projection in GeoTIFF, and its keys with their numbers in
/// the order of the keys. `None`: GeoTIFF has no method for it.
fn projected_keys(spec: &ProjectionSpec) -> Option<(u16, Vec<(u16, f64)>)> {
    let ProjectionSpec {
        lon0,
        lat0,
        lat1,
        lat2,
        ..
    } = *spec;
    // The false easting and the false northing.
    let origin = [(3082, 0.0), (3083, 0.0)];
    let center = vec![origin[0], origin[1], (3088, lon0), (3089, lat0)];
    let natural = |lat: f64| {
        let [east, north] = origin;
        vec![(3080, lon0), (3081, lat), east, north, (3092, 1.0)]
    };
    Some(match spec.kind {
        ProjectionKind::Equirectangular => {
            let mut keys = vec![(3078, 0.0)];
            keys.extend(center);
            (17, keys)
        }
        ProjectionKind::EqualEarth => return None,
        ProjectionKind::Mercator => (7, natural(0.0)),
        ProjectionKind::TransverseMercator => (1, natural(lat0)),
        ProjectionKind::LambertAzimuthal => (10, center),
        ProjectionKind::Orthographic => (21, center),
        ProjectionKind::Stereographic => {
            let mut keys = center;
            keys.push((3092, 1.0));
            (14, keys)
        }
        ProjectionKind::PolarStereographic => (
            15,
            vec![
                (3081, lat0),
                origin[0],
                origin[1],
                (3092, 1.0),
                (3095, lon0),
            ],
        ),
        ProjectionKind::LambertConformal => (
            8,
            vec![
                (3078, lat1),
                (3079, lat2),
                (3084, lon0),
                (3085, lat0),
                (3086, 0.0),
                (3087, 0.0),
            ],
        ),
        ProjectionKind::AlbersEqualArea => (
            11,
            vec![
                (3078, lat1),
                (3079, lat2),
                (3080, lon0),
                (3081, lat0),
                origin[0],
                origin[1],
            ],
        ),
    })
}

/// The Equal Earth projection in the text format of Esri.
fn esri_text(spec: &ProjectionSpec, name: &str, radius_m: f64) -> String {
    let name = name.replace('"', "_");
    let lon0 = spec.lon0;
    format!(
        "ESRI PE String = PROJCS[\"{name}\",GEOGCS[\"{name}\",DATUM[\"{name}\",\
         SPHEROID[\"{name}\",{radius_m:?},0.0]],PRIMEM[\"Greenwich\",0.0],\
         UNIT[\"Degree\",0.0174532925199433]],PROJECTION[\"Equal_Earth\"],\
         PARAMETER[\"False_Easting\",0.0],PARAMETER[\"False_Northing\",0.0],\
         PARAMETER[\"Central_Meridian\",{lon0:?}],UNIT[\"Meter\",1.0]]"
    )
}

/// Escapes text for XML. A character outside ASCII becomes a character
/// reference, because a TIFF text tag holds ASCII only.
fn escape_xml(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&apos;",
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c => out += &format!("&#x{:X};", c as u32),
        }
    }
    out
}

/// The offset as a classic TIFF holds it.
fn offset_32(offset: u64) -> Result<u32, GeoTiffError> {
    u32::try_from(offset).map_err(|_| GeoTiffError::TooLarge)
}

/// The largest count of sample bytes in a classic TIFF. A larger image is a BigTIFF.
const CLASSIC_LIMIT: u64 = u32::MAX as u64;

/// Fills the rows of one strip, applies the predictor, and compresses them.
///
/// Levels use the horizontal predictor. Values use the floating-point
/// predictor: the bytes of a row in planes, most significant first, then the
/// horizontal predictor on the bytes.
fn pack_strip(strip: u32, tags: &GeoTiff, rows: Rows) -> std::io::Result<Vec<u8>> {
    let first = strip * ROWS_PER_STRIP;
    let last = (first + ROWS_PER_STRIP).min(tags.height);
    let width = tags.width as usize;
    let mut bytes = vec![0u8; width * tags.sample.bytes() as usize];
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(6));
    match rows {
        Rows::Levels(fill) => {
            let mut row = vec![0u16; width];
            for j in first..last {
                fill(j as usize, &mut row);
                for i in (1..row.len()).rev() {
                    row[i] = row[i].wrapping_sub(row[i - 1]);
                }
                // The encoder writes the header in the byte order of the machine.
                for (i, v) in row.iter().enumerate() {
                    bytes[2 * i..2 * i + 2].copy_from_slice(&v.to_ne_bytes());
                }
                encoder.write_all(&bytes)?;
            }
        }
        Rows::Values(fill) => {
            let mut row = vec![0f32; width];
            for j in first..last {
                fill(j as usize, &mut row);
                for (i, v) in row.iter().enumerate() {
                    for (k, b) in v.to_be_bytes().into_iter().enumerate() {
                        bytes[k * width + i] = b;
                    }
                }
                for i in (1..bytes.len()).rev() {
                    bytes[i] = bytes[i].wrapping_sub(bytes[i - 1]);
                }
                encoder.write_all(&bytes)?;
            }
        }
    }
    encoder.finish()
}

/// Writes a GeoTIFF with one band. An image with more than 4 GB of samples
/// is a BigTIFF.
///
/// `progress(rows_done)` runs after each batch. If it returns false, the
/// write stops with [`GeoTiffError::Stopped`].
pub fn write<W: Write + Seek>(
    out: W,
    tags: &GeoTiff,
    rows: Rows,
    progress: &(dyn Fn(u32) -> bool + Sync),
) -> Result<(), GeoTiffError> {
    write_with_limit(out, tags, rows, progress, CLASSIC_LIMIT)
}

/// Writes a BigTIFF if the sample bytes are more than `limit`.
fn write_with_limit<W: Write + Seek>(
    mut out: W,
    tags: &GeoTiff,
    rows: Rows,
    progress: &(dyn Fn(u32) -> bool + Sync),
    limit: u64,
) -> Result<(), GeoTiffError> {
    if tags.width == 0 || tags.height == 0 {
        return Err(GeoTiffError::Empty);
    }
    if rows.sample() != tags.sample {
        return Err(GeoTiffError::Write {
            message: "the rows do not match the sample type".to_string(),
        });
    }
    let mut pack = |strips: Range<u32>| -> Result<Vec<Vec<u8>>, GeoTiffError> {
        Ok(in_threads(strips, |strip| pack_strip(strip, tags, rows))?)
    };
    write_strips(&mut out, tags, &mut pack, progress, limit)
}

/// Runs `pack` for each strip on a thread of its own.
fn in_threads(
    strips: Range<u32>,
    pack: impl Fn(u32) -> std::io::Result<Vec<u8>> + Sync,
) -> std::io::Result<Vec<Vec<u8>>> {
    let pack = &pack;
    thread::scope(|scope| {
        let handles: Vec<_> = strips.map(|s| scope.spawn(move || pack(s))).collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .collect()
    })
}

/// Makes the compressed bytes of a range of strips. The ranges come in order.
type Pack<'a> = &'a mut dyn FnMut(Range<u32>) -> Result<Vec<Vec<u8>>, GeoTiffError>;

/// Writes a BigTIFF if the sample bytes are more than `limit`.
fn write_strips<W: Write + Seek>(
    mut out: W,
    tags: &GeoTiff,
    pack: Pack,
    progress: &(dyn Fn(u32) -> bool + Sync),
    limit: u64,
) -> Result<(), GeoTiffError> {
    let size = tags.width as u64 * tags.height as u64 * tags.sample.bytes();
    if size > limit {
        write_kind(TiffEncoder::new_big(&mut out)?, true, tags, pack, progress)?;
    } else {
        write_kind(TiffEncoder::new(&mut out)?, false, tags, pack, progress)?;
    }
    out.flush()?;
    Ok(())
}

fn write_kind<W: Write + Seek, K: TiffKind>(
    mut encoder: TiffEncoder<W, K>,
    big: bool,
    tags: &GeoTiff,
    pack: Pack,
    progress: &(dyn Fn(u32) -> bool + Sync),
) -> Result<(), GeoTiffError> {
    let strips = tags.height.div_ceil(ROWS_PER_STRIP);
    let threads = thread::available_parallelism().map_or(1, |n| n.get() as u32);

    let mut dir = encoder.image_directory()?;
    let mut offsets: Vec<u64> = Vec::with_capacity(strips as usize);
    let mut counts: Vec<u64> = Vec::with_capacity(strips as usize);
    let mut first = 0;
    while first < strips {
        let end = strips.min(first.saturating_add(threads));
        // The memory holds the strips of one batch only.
        let batch = pack(first..end)?;
        for packed in batch {
            let offset = dir.write_data(&packed[..])?;
            if !big {
                offset_32(offset + packed.len() as u64)?;
            }
            offsets.push(offset);
            counts.push(packed.len() as u64);
        }
        first = end;
        if !progress((first * ROWS_PER_STRIP).min(tags.height)) {
            return Err(GeoTiffError::Stopped);
        }
    }

    let crs = tags.geo_keys();
    let metadata = tags.metadata();
    if big {
        dir.write_tag(Tag::StripOffsets, &offsets[..])?;
        dir.write_tag(Tag::StripByteCounts, &counts[..])?;
    } else {
        // The tag values and the directory come after the strips.
        let crs = (crs.as_ref()).map_or(0, |(ascii, keys, _)| ascii.len() + keys.len() * 2);
        let tail = 8 * strips as u64 + (crs + metadata.len()) as u64 + 1024;
        if let Some((&offset, &count)) = offsets.last().zip(counts.last()) {
            offset_32(offset + count + tail)?;
        }
        let narrow = |v: &[u64]| {
            v.iter()
                .map(|&x| offset_32(x))
                .collect::<Result<Vec<_>, _>>()
        };
        dir.write_tag(Tag::StripOffsets, &narrow(&offsets)?[..])?;
        dir.write_tag(Tag::StripByteCounts, &narrow(&counts)?[..])?;
    }
    let (bits, format, predictor, samples) = match tags.sample {
        Sample::Level16 => (16u16, 1u16, 2u16, 1u16),
        Sample::Float32 => (32, 3, 3, 1),
        Sample::Rgba8 => (8, 1, 2, 4),
    };
    let color = tags.sample == Sample::Rgba8;
    dir.write_tag(Tag::ImageWidth, tags.width)?;
    dir.write_tag(Tag::ImageLength, tags.height)?;
    dir.write_tag(Tag::BitsPerSample, &vec![bits; samples.into()][..])?;
    dir.write_tag(Tag::Compression, 8u16)?;
    dir.write_tag(Tag::PhotometricInterpretation, if color { 2u16 } else { 1 })?;
    dir.write_tag(Tag::SamplesPerPixel, samples)?;
    dir.write_tag(Tag::RowsPerStrip, ROWS_PER_STRIP)?;
    dir.write_tag(Tag::PlanarConfiguration, 1u16)?;
    dir.write_tag(Tag::Predictor, predictor)?;
    dir.write_tag(Tag::SampleFormat, &vec![format; samples.into()][..])?;
    if color {
        // The fourth sample is an alpha that the colors do not include.
        dir.write_tag(Tag::ExtraSamples, &[2u16][..])?;
    }
    let [west, east, south, north] = tags.bounds;
    let scale = [
        (east - west) / tags.width as f64,
        (north - south) / tags.height as f64,
        0.0f64,
    ];
    dir.write_tag(Tag::ModelPixelScaleTag, &scale[..])?;
    // Pixel corner (0, 0) is at the north-west corner.
    let tiepoint = [0.0f64, 0.0, 0.0, west, north, 0.0];
    dir.write_tag(Tag::ModelTiepointTag, &tiepoint[..])?;
    if let Some((ascii, keys, doubles)) = crs {
        dir.write_tag(Tag::GeoKeyDirectoryTag, &keys[..])?;
        dir.write_tag(Tag::GeoDoubleParamsTag, &doubles[..])?;
        dir.write_tag(Tag::GeoAsciiParamsTag, ascii.as_str())?;
    }
    if !color {
        dir.write_tag(GDAL_METADATA, metadata.as_str())?;
    }
    if let Some(nodata) = tags.nodata {
        dir.write_tag(GDAL_NODATA, nodata)?;
    }
    dir.finish()?;
    Ok(())
}

/// Writes a GeoTIFF file. See [`write`].
///
/// Makes the parent folders, and removes the file if the write fails or stops.
pub fn write_file(
    path: &Path,
    tags: &GeoTiff,
    rows: Rows,
    progress: &(dyn Fn(u32) -> bool + Sync),
) -> Result<(), GeoTiffError> {
    with_file(path, |out| write(out, tags, rows, progress))
}

/// Writes a GeoTIFF file of [`Sample::Rgba8`]. `next(j, out)` fills row j
/// with the bytes of its pixels. It gets each row one time, in order, and it
/// returns false to stop the write. See [`write_file`].
pub fn write_rgba_file(
    path: &Path,
    tags: &GeoTiff,
    next: &mut dyn FnMut(usize, &mut [u8]) -> bool,
    progress: &(dyn Fn(u32) -> bool + Sync),
) -> Result<(), GeoTiffError> {
    if tags.width == 0 || tags.height == 0 {
        return Err(GeoTiffError::Empty);
    }
    let line = tags.width as usize * 4;
    let mut pack = |strips: Range<u32>| -> Result<Vec<Vec<u8>>, GeoTiffError> {
        let start = strips.start;
        let top = start * ROWS_PER_STRIP;
        let bottom = (strips.end * ROWS_PER_STRIP).min(tags.height);
        let mut bytes = vec![0u8; line * (bottom - top) as usize];
        for (row, out) in bytes.chunks_exact_mut(line).enumerate() {
            if !next(top as usize + row, out) {
                return Err(GeoTiffError::Stopped);
            }
        }
        let parts: Vec<&[u8]> = bytes.chunks(line * ROWS_PER_STRIP as usize).collect();
        let packed = in_threads(strips, |strip| {
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(6));
            let mut row = vec![0u8; line];
            for source in parts[(strip - start) as usize].chunks_exact(line) {
                row.copy_from_slice(source);
                // The horizontal predictor of each channel.
                for i in (4..line).rev() {
                    row[i] = row[i].wrapping_sub(row[i - 4]);
                }
                encoder.write_all(&row)?;
            }
            encoder.finish()
        });
        Ok(packed?)
    };
    let tags = &GeoTiff {
        sample: Sample::Rgba8,
        ..tags.clone()
    };
    with_file(path, |out| {
        write_strips(out, tags, &mut pack, progress, CLASSIC_LIMIT)
    })
}

/// Makes the file and its parent folders, and runs `write` on it. Removes
/// the file if `write` fails.
fn with_file(
    path: &Path,
    write: impl FnOnce(BufWriter<File>) -> Result<(), GeoTiffError>,
) -> Result<(), GeoTiffError> {
    let io = |message: String| GeoTiffError::Io {
        path: path.to_path_buf(),
        message,
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| io(e.to_string()))?;
    }
    let file = File::create(path).map_err(|e| io(e.to_string()))?;
    write(BufWriter::new(file)).map_err(|e| {
        let _ = fs::remove_file(path);
        match e {
            GeoTiffError::Write { message } => io(message),
            e => e,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::io::Cursor;
    use std::process::Command;
    use std::sync::atomic::{AtomicU32, Ordering};

    use tiff::ColorType;
    use tiff::decoder::{Decoder, DecodingResult};

    /// A level that changes along the row and from row to row, with wraps.
    fn level(i: usize, j: usize) -> u16 {
        (i * 7919 + j * 104729 + (i * j) % 251) as u16
    }

    fn pattern(j: usize, out: &mut [u16]) {
        for (i, v) in out.iter_mut().enumerate() {
            *v = level(i, j);
        }
    }

    fn expected(width: u32, height: u32) -> Vec<u16> {
        (0..height as usize)
            .flat_map(|j| (0..width as usize).map(move |i| level(i, j)))
            .collect()
    }

    fn tags(width: u32, height: u32) -> GeoTiff {
        GeoTiff::new(&vale_store::World::default(), None, width, height)
    }

    fn bytes(tags: &GeoTiff) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        write(&mut out, tags, Rows::Levels(&pattern), &|_| true).unwrap();
        out.into_inner()
    }

    /// A height that needs more than one batch and ends in a short strip.
    fn tall() -> u32 {
        let threads = thread::available_parallelism().map_or(1, |n| n.get() as u32);
        ROWS_PER_STRIP * (2 * threads + 1) + 5
    }

    #[test]
    fn file_reads_back_with_the_same_samples_and_tags() {
        for (width, height) in [(37, 53), (5, tall()), (1, 1)] {
            let tags = tags(width, height);
            let mut d = Decoder::new(Cursor::new(bytes(&tags))).unwrap();
            assert_eq!(d.dimensions().unwrap(), (width, height));
            assert_eq!(d.colortype().unwrap(), ColorType::Gray(16));
            assert_eq!(d.get_tag_u32(Tag::Compression).unwrap(), 8);
            assert_eq!(d.get_tag_u32(Tag::Predictor).unwrap(), 2);
            assert_eq!(d.get_tag_u32(Tag::RowsPerStrip).unwrap(), ROWS_PER_STRIP);
            assert_eq!(d.get_tag_u32(Tag::SampleFormat).unwrap(), 1);
            assert_eq!(
                d.get_tag_u32_vec(Tag::StripOffsets).unwrap().len() as u32,
                height.div_ceil(ROWS_PER_STRIP)
            );
            match d.read_image().unwrap() {
                DecodingResult::U16(levels) => assert_eq!(levels, expected(width, height)),
                _ => panic!("the samples are not 16-bit"),
            }
        }
    }

    #[test]
    fn geo_tags_place_the_image_on_the_sphere_of_the_world() {
        let tags = tags(37, 53);
        let mut d = Decoder::new(Cursor::new(bytes(&tags))).unwrap();
        assert_eq!(
            d.get_tag_f64_vec(Tag::ModelPixelScaleTag).unwrap(),
            [360.0 / 37.0, 180.0 / 53.0, 0.0]
        );
        assert_eq!(
            d.get_tag_f64_vec(Tag::ModelTiepointTag).unwrap(),
            [0.0, 0.0, 0.0, -180.0, 90.0, 0.0]
        );
        assert_eq!(
            d.get_tag_f64_vec(Tag::GeoDoubleParamsTag).unwrap(),
            [6371000.0, 6371000.0, 0.0]
        );
        assert_eq!(
            d.get_tag_ascii_string(Tag::GeoAsciiParamsTag).unwrap(),
            "New world|GCS Name = New world|Datum = New world|Ellipsoid = New world|Primem = Greenwich|"
        );
        #[rustfmt::skip]
        let keys = [
            1, 1, 0, 11,
            1024, 0, 1, 2,
            1025, 0, 1, 1,
            1026, 34737, 10, 0,
            2048, 0, 1, 32767,
            2049, 34737, 80, 10,
            2050, 0, 1, 32767,
            2054, 0, 1, 9102,
            2056, 0, 1, 32767,
            2057, 34736, 1, 0,
            2058, 34736, 1, 1,
            2061, 34736, 1, 2,
        ];
        assert_eq!(d.get_tag_u16_vec(Tag::GeoKeyDirectoryTag).unwrap(), keys);
    }

    #[test]
    fn metadata_gives_the_offset_the_scale_and_the_unit() {
        let mut d = Decoder::new(Cursor::new(bytes(&tags(4, 2)))).unwrap();
        assert_eq!(
            d.get_tag_ascii_string(GDAL_METADATA).unwrap(),
            "<GDALMetadata>\n  \
             <Item name=\"OFFSET\" sample=\"0\" role=\"offset\">-6000</Item>\n  \
             <Item name=\"SCALE\" sample=\"0\" role=\"scale\">0.18310826276035705</Item>\n  \
             <Item name=\"UNITTYPE\" sample=\"0\" role=\"unittype\">m</Item>\n\
             </GDALMetadata>\n"
        );
    }

    #[test]
    fn raster_record_gives_the_value_range_and_the_unit() {
        let world = vale_store::World {
            radius_km: 1200.5,
            ..Default::default()
        };
        let raster = vale_store::Raster {
            id: vale_store::RasterId(1),
            face_size: 16,
            display: vale_store::RasterDisplay::Bands,
            smoothing: vale_store::Smoothing::default(),
            hillshade: vale_store::Hillshade::default(),
            rivers: true,
            lines: true,
            unit: "<°C & more>".to_string(),
            value_min: -40.0,
            value_max: 25.535,
            base: 0,
            rock: None,
            stops: Vec::new(),
            colors: Vec::new(),
            names: Vec::new(),
            opacity: 1.0,
            blend: vale_store::BlendMode::Normal,
        };
        let mut tags = GeoTiff::new(&world, Some(&raster), 4, 2);
        assert_eq!(tags.radius_m, 1200500.0);
        let xml = tags.metadata();
        assert!(xml.contains(">-40</Item>"), "{xml}");
        assert!(xml.contains("role=\"scale\">0.001</Item>"), "{xml}");
        assert!(xml.contains(">&lt;&#xB0;C &amp; more&gt;</Item>"), "{xml}");
        let mut d = Decoder::new(Cursor::new(bytes(&tags))).unwrap();
        assert_eq!(d.get_tag_ascii_string(GDAL_METADATA).unwrap(), xml);

        tags.unit.clear();
        assert!(!tags.metadata().contains("UNITTYPE"));
    }

    #[test]
    fn import_reads_the_levels_of_its_own_export() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep/folder/world.tif");
        write_file(&path, &tags(37, 53), Rows::Levels(&pattern), &|_| true).unwrap();
        let g = crate::raster::read_file(&path).unwrap();
        assert_eq!((g.width, g.height), (37, 53));
        assert_eq!(g.levels, expected(37, 53));
    }

    #[test]
    fn world_name_becomes_ascii_with_matching_lengths() {
        for (name, ascii) in [("Żeł|a\0 é", "_e__a_ _"), ("", "World")] {
            let mut tags = tags(4, 2);
            tags.crs_name = name.to_string();
            let mut d = Decoder::new(Cursor::new(bytes(&tags))).unwrap();
            let params = d.get_tag_ascii_string(Tag::GeoAsciiParamsTag).unwrap();
            assert!(params.is_ascii());
            let keys = d.get_tag_u16_vec(Tag::GeoKeyDirectoryTag).unwrap();
            let text = |id: u16| {
                let key = keys.chunks(4).find(|k| k[0] == id).unwrap();
                assert_eq!(key[1], 34737);
                &params[key[3] as usize..(key[3] + key[2]) as usize]
            };
            assert_eq!(text(1026), format!("{ascii}|"));
            assert_eq!(
                text(2049),
                format!(
                    "GCS Name = {ascii}|Datum = {ascii}|Ellipsoid = {ascii}|Primem = Greenwich|"
                )
            );
            assert_eq!(text(1026).len() + text(2049).len(), params.len());
        }
    }

    #[test]
    fn failed_write_removes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("world.tif");
        let result = write_file(&path, &tags(4, 0), Rows::Levels(&pattern), &|_| true);
        assert!(matches!(result, Err(GeoTiffError::Empty)));
        assert!(!path.exists());
    }

    #[test]
    fn offset_past_4_gb_is_an_error() {
        assert_eq!(offset_32(u32::MAX as u64).unwrap(), u32::MAX);
        let e = offset_32(u32::MAX as u64 + 1).unwrap_err();
        assert!(matches!(e, GeoTiffError::TooLarge));
        assert!(e.to_string().contains("4 GB"));
    }

    #[test]
    fn progress_reaches_the_height() {
        let height = tall();
        let last = AtomicU32::new(0);
        let calls = AtomicU32::new(0);
        let progress = |rows: u32| {
            assert!(rows > last.swap(rows, Ordering::Relaxed));
            calls.fetch_add(1, Ordering::Relaxed);
            true
        };
        write(
            Cursor::new(Vec::new()),
            &tags(5, height),
            Rows::Levels(&pattern),
            &progress,
        )
        .unwrap();
        assert_eq!(last.load(Ordering::Relaxed), height);
        assert_eq!(calls.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn gdalinfo_reads_the_place_and_the_value_range() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("world.tif");
        write_file(&path, &tags(64, 32), Rows::Levels(&pattern), &|_| true).unwrap();
        // A machine without GDAL skips the test.
        let Ok(output) = Command::new("gdalinfo").arg(&path).output() else {
            return;
        };
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{text}");
        for part in [
            "Origin = (-180",
            "Pixel Size = (5.625",
            "Type=UInt16",
            "Offset: -6000",
            "6371000",
        ] {
            assert!(text.contains(part), "no {part:?} in:\n{text}");
        }
    }

    #[test]
    fn gdalinfo_reads_the_place_of_a_float_region() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("region.tif");
        write_file(&path, &region(64, 32), Rows::Values(&values), &|_| true).unwrap();
        // A machine without GDAL skips the test.
        let Ok(output) = Command::new("gdalinfo").arg(&path).output() else {
            return;
        };
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{text}");
        for part in [
            "Origin = (100",
            "Pixel Size = (2.5",
            "Type=Float32",
            "Unit Type: m",
        ] {
            assert!(text.contains(part), "no {part:?} in:\n{text}");
        }
        assert!(!text.contains("Offset:"), "{text}");
    }

    /// A value with a fraction and a sign that change along the row and from row to row.
    fn value(i: usize, j: usize) -> f32 {
        ((i * 31 + j * 17) % 997) as f32 * 1.37 - 600.25 + (i as f32 * 0.1).sin()
    }

    fn values(j: usize, out: &mut [f32]) {
        for (i, v) in out.iter_mut().enumerate() {
            *v = value(i, j);
        }
    }

    fn expected_values(width: u32, height: u32) -> Vec<f32> {
        (0..height as usize)
            .flat_map(|j| (0..width as usize).map(move |i| value(i, j)))
            .collect()
    }

    /// Float values in a region that crosses the antimeridian.
    fn region(width: u32, height: u32) -> GeoTiff {
        GeoTiff {
            bounds: [100.0, 260.0, -30.0, 50.0],
            sample: Sample::Float32,
            ..tags(width, height)
        }
    }

    #[test]
    fn float_file_reads_back_with_the_same_values_and_no_scale() {
        for (width, height) in [(37, 53), (5, tall()), (1, 1)] {
            let mut out = Cursor::new(Vec::new());
            let tags = region(width, height);
            write(&mut out, &tags, Rows::Values(&values), &|_| true).unwrap();
            let mut d = Decoder::new(Cursor::new(out.into_inner())).unwrap();
            assert_eq!(d.dimensions().unwrap(), (width, height));
            assert_eq!(d.colortype().unwrap(), ColorType::Gray(32));
            assert_eq!(d.get_tag_u32(Tag::Compression).unwrap(), 8);
            assert_eq!(d.get_tag_u32(Tag::Predictor).unwrap(), 3);
            assert_eq!(d.get_tag_u32(Tag::SampleFormat).unwrap(), 3);
            assert_eq!(
                d.get_tag_ascii_string(GDAL_METADATA).unwrap(),
                "<GDALMetadata>\n  \
                 <Item name=\"UNITTYPE\" sample=\"0\" role=\"unittype\">m</Item>\n\
                 </GDALMetadata>\n"
            );
            match d.read_image().unwrap() {
                DecodingResult::F32(v) => assert_eq!(v, expected_values(width, height)),
                _ => panic!("the samples are not 32-bit floats"),
            }
        }
    }

    #[test]
    fn region_has_the_tiepoint_and_the_pixel_scale_of_its_bounds() {
        let mut out = Cursor::new(Vec::new());
        write(&mut out, &region(64, 32), Rows::Values(&values), &|_| true).unwrap();
        let mut d = Decoder::new(Cursor::new(out.into_inner())).unwrap();
        assert_eq!(
            d.get_tag_f64_vec(Tag::ModelPixelScaleTag).unwrap(),
            [2.5, 2.5, 0.0]
        );
        assert_eq!(
            d.get_tag_f64_vec(Tag::ModelTiepointTag).unwrap(),
            [0.0, 0.0, 0.0, 100.0, 50.0, 0.0]
        );
    }

    #[test]
    fn rows_that_do_not_match_the_sample_are_an_error() {
        let result = write(
            Cursor::new(Vec::new()),
            &region(4, 2),
            Rows::Levels(&pattern),
            &|_| true,
        );
        assert!(matches!(result, Err(GeoTiffError::Write { .. })));
    }

    #[test]
    fn stopped_write_removes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("world.tif");
        let calls = AtomicU32::new(0);
        let progress = |_| {
            calls.fetch_add(1, Ordering::Relaxed);
            false
        };
        let result = write_file(&path, &tags(5, tall()), Rows::Levels(&pattern), &progress);
        assert!(matches!(result, Err(GeoTiffError::Stopped)));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(!path.exists());
    }

    #[test]
    fn large_image_is_a_bigtiff() {
        let (width, height) = (37, tall());
        let limit = width as u64 * height as u64 * 2 - 1;
        let mut out = Cursor::new(Vec::new());
        let tags = tags(width, height);
        let rows = Rows::Levels(&pattern);
        write_with_limit(&mut out, &tags, rows, &|_| true, limit).unwrap();
        let bytes = out.into_inner();
        assert_eq!(u16::from_ne_bytes([bytes[2], bytes[3]]), 43);
        let mut d = Decoder::new(Cursor::new(bytes)).unwrap();
        assert_eq!(d.get_tag_f64_vec(Tag::ModelTiepointTag).unwrap()[3], -180.0);
        match d.read_image().unwrap() {
            DecodingResult::U16(levels) => assert_eq!(levels, expected(width, height)),
            _ => panic!("the samples are not 16-bit"),
        }

        // At the limit, the file is a classic TIFF.
        let mut out = Cursor::new(Vec::new());
        write_with_limit(&mut out, &tags, rows, &|_| true, limit + 1).unwrap();
        let bytes = out.into_inner();
        assert_eq!(u16::from_ne_bytes([bytes[2], bytes[3]]), 42);
    }

    /// The numbers of the keys of a projection, by the key.
    fn keys_of(spec: ProjectionSpec) -> (Vec<[u16; 4]>, Vec<f64>, String) {
        let mut tags = tags(8, 4);
        tags.projection = Some(spec);
        let (ascii, keys, doubles) = tags.geo_keys().unwrap();
        (keys.as_chunks::<4>().0.to_vec(), doubles, ascii)
    }

    #[test]
    fn a_projection_has_its_method_and_its_numbers() {
        for kind in ProjectionKind::ALL {
            let mut spec = ProjectionSpec::new(kind, 25.0, 40.0);
            (spec.lat1, spec.lat2) = (31.0, 52.0);
            let spec = spec.normalized();
            let (keys, doubles, ascii) = keys_of(spec);
            assert_eq!(usize::from(keys[0][3]), keys.len() - 1, "{kind:?}");
            assert!(keys[1..].is_sorted_by_key(|k| k[0]), "{kind:?}");
            assert!(ascii.is_ascii());
            let number = |key: u16| {
                let found = keys.iter().find(|k| k[0] == key)?;
                Some(doubles[usize::from(found[3])])
            };
            if kind == ProjectionKind::EqualEarth {
                let text = keys.iter().find(|k| k[0] == 3073).unwrap();
                let (len, at) = (usize::from(text[2]), usize::from(text[3]));
                let text = &ascii[at..at + len];
                assert!(text.starts_with("ESRI PE String = PROJCS["), "{text}");
                assert!(text.contains("\"Central_Meridian\",25.0]"), "{text}");
                assert!(text.ends_with("]|"), "{text}");
                continue;
            }
            let longitudes = [3080, 3084, 3088, 3095].map(number);
            assert_eq!(longitudes.into_iter().flatten().collect::<Vec<_>>(), [25.0]);
            if kind.has_origin_latitude() {
                let latitudes = [3081, 3085, 3089].map(number);
                let latitudes: Vec<f64> = latitudes.into_iter().flatten().collect();
                assert_eq!(latitudes, [spec.lat0], "{kind:?}");
            }
            if kind.is_conic() {
                assert_eq!((number(3078), number(3079)), (Some(31.0), Some(52.0)));
            }
        }
        let oblique = ProjectionSpec {
            azimuth: Some(45.0),
            ..ProjectionSpec::default()
        };
        assert!(!describes(&oblique));
        let mut tags = tags(8, 4);
        tags.projection = Some(oblique);
        assert!(tags.geo_keys().is_none());
    }

    #[test]
    fn a_color_file_reads_back_with_the_same_pixels() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.tif");
        let (width, height) = (37, tall());
        let color = |i: usize, j: usize, c: usize| (i * 7 + j * 13 + c * 91) as u8;
        let mut seen = 0;
        let mut next = |j: usize, out: &mut [u8]| {
            assert_eq!(j, seen);
            seen += 1;
            for (k, v) in out.iter_mut().enumerate() {
                *v = color(k / 4, j, k % 4);
            }
            true
        };
        write_rgba_file(&path, &tags(width, height), &mut next, &|_| true).unwrap();
        let image = image::open(&path).unwrap().into_rgba8();
        assert_eq!(image.dimensions(), (width, height));
        for (x, y, p) in image.enumerate_pixels() {
            let expected = [0, 1, 2, 3].map(|c| color(x as usize, y as usize, c));
            assert_eq!(p.0, expected, "{x} {y}");
        }

        let mut stop = |j: usize, _: &mut [u8]| j < 5;
        let result = write_rgba_file(&path, &tags(width, height), &mut stop, &|_| true);
        assert!(matches!(result, Err(GeoTiffError::Stopped)));
        assert!(!path.exists());
    }
}
