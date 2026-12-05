//! The reference files: the observations on the cells of one grid.
//!
//! A file starts with the 8 bytes `ISOREF01`. One zlib stream follows. It
//! holds a header of text, the kind of each cell, the class of the map of
//! Beck et al. (2023) of each cell, and one plane of 16-bit values for each
//! period of each field. `docs/isotherm/SCIENCE.md` describes the format
//! under "Observations for the checks".

use std::io::{Read, Write};
use std::path::PathBuf;

use isotherm_classify::{Class, classify_daily};

use crate::Grid;

/// The first bytes of a reference file.
pub const MAGIC: &[u8; 8] = b"ISOREF01";

/// The stored value of a missing value.
const MISSING: i16 = i16::MIN;

/// The reference values of the land points of the 1° climatology.
const EARTH_POINTS: &str = include_str!("../../data/observations/earth-points.txt");

/// What a cell is in the observations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Neither,
    /// The climatology of Beck et al. covers half of the cell or more.
    Land,
    /// Not land, and the ERA5 sea covers half of the cell or more.
    Sea,
}

/// One field of a reference file.
#[derive(Clone, Debug, PartialEq)]
pub struct ReferenceField {
    pub key: String,
    pub unit: String,
    /// A stored value `q` is the value `offset + scale q`.
    pub scale: f64,
    pub offset: f64,
    /// One value for each cell, for each month or for the year. NaN is no
    /// data.
    pub planes: Vec<Vec<f32>>,
}

impl ReferenceField {
    /// The twelve months, or `None` for a field of the year.
    pub fn months(&self) -> Option<[&[f32]; 12]> {
        (self.planes.len() == 12).then(|| std::array::from_fn(|m| &self.planes[m][..]))
    }

    /// The yearly mean of each cell. NaN where a month has no data.
    pub fn year(&self) -> Vec<f32> {
        if self.planes.len() == 1 {
            return self.planes[0].clone();
        }
        let k = self.planes.len() as f32;
        (0..self.planes[0].len())
            .map(|i| self.planes.iter().map(|p| p[i]).sum::<f32>() / k)
            .collect()
    }
}

/// The observed monthly temperature of a cell.
#[derive(Clone, Debug, PartialEq)]
pub enum CellReference {
    /// The surface air temperature over the land of the cell, in °C, at
    /// the mean height of the land.
    Land([f64; 12]),
    /// The surface air temperature over the sea of the cell, in °C.
    Sea([f64; 12]),
    /// A cell that is neither half land nor half sea, or has no data.
    Neither,
}

/// The observations on the cells of one grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub face_size: usize,
    /// The attribution of the data sets, one line each, with the `#`.
    pub comments: Vec<String>,
    /// The yearly global mean of the surface air temperature, in °C.
    pub global_mean_c: f64,
    /// The sea-ice extent of each month on this grid, in km²: the area of
    /// the cells with at least 15 % ice. The northern hemisphere first.
    pub ice_extent_km2: [[f64; 12]; 2],
    /// The latitude and the longitude of each cell center, in degrees.
    pub centers: Vec<(f64, f64)>,
    pub kind: Vec<Kind>,
    /// The class of the area majority of the map of Beck et al. (2023)
    /// over the land of each cell.
    pub beck_majority: Vec<Option<Class>>,
    pub fields: Vec<ReferenceField>,
    /// The land points of the 1° climatology, without Antarctica.
    pub points: Vec<PointReference>,
}

/// The observed yearly mean of a land point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointReference {
    /// The latitude and the longitude of the point, in degrees.
    pub lat: f64,
    pub lon: f64,
    /// The mean height of the land of the point, in m.
    pub height_m: f64,
    /// The yearly mean surface air temperature, in °C.
    pub year_c: f64,
    /// The yearly mean precipitation, in mm/day, if the file has it.
    pub precipitation: Option<f64>,
}

/// Reads a file of points: rows `point LAT LON HEIGHT_M YEAR_C`, with the
/// precipitation in mm/day as a fifth number if the file has it. Lines that
/// start with `#` are comments.
pub fn parse_points(text: &str) -> Result<Vec<PointReference>, String> {
    let mut points = Vec::new();
    for (k, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let error = || format!("line {}: not a point", k + 1);
        let mut words = line.split_whitespace();
        if words.next() != Some("point") {
            return Err(error());
        }
        let numbers: Vec<f64> = words
            .map(|w| w.parse::<f64>().map_err(|_| error()))
            .collect::<Result<_, _>>()?;
        let (lat, lon, height_m, year_c, precipitation) = match numbers[..] {
            [lat, lon, h, t] => (lat, lon, h, t, None),
            [lat, lon, h, t, p] => (lat, lon, h, t, Some(p)),
            _ => return Err(error()),
        };
        points.push(PointReference {
            lat,
            lon,
            height_m,
            year_c,
            precipitation,
        });
    }
    Ok(points)
}

/// The folder of the reference file of a grid. `ISOTHERM_REFERENCE_DIR`
/// sets it for every grid. Without it, the files of 32 and 64 are in the
/// crate, and the larger ones are in the target folder of the workspace.
pub fn reference_dir(face_size: usize) -> PathBuf {
    if let Some(dir) = std::env::var_os("ISOTHERM_REFERENCE_DIR") {
        return dir.into();
    }
    if face_size <= 64 {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/data/observations"))
    } else {
        PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/isotherm-data/reference"
        ))
    }
}

impl Reference {
    /// The reference of the Earth preset on a grid of `face_size`.
    pub fn earth(face_size: usize) -> Result<Reference, String> {
        let path = reference_dir(face_size).join(format!("earth-{face_size}.bin"));
        let bytes = std::fs::read(&path).map_err(|_| {
            format!(
                "No reference values for a grid of {face_size}. Run scripts/isotherm-data/observations.sh {face_size}."
            )
        })?;
        let mut reference =
            Reference::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        if reference.face_size != face_size {
            return Err(format!(
                "{}: the file is for a grid of {}",
                path.display(),
                reference.face_size
            ));
        }
        reference.points = parse_points(EARTH_POINTS)?;
        Ok(reference)
    }

    /// The field with the key, if the file has it.
    pub fn field(&self, key: &str) -> Option<&ReferenceField> {
        self.fields.iter().find(|f| f.key == key)
    }

    /// The observed monthly temperature of a cell.
    pub fn cell(&self, i: usize) -> CellReference {
        let Some(t) = self.field("temperature").and_then(|f| f.months()) else {
            return CellReference::Neither;
        };
        let months: [f64; 12] = std::array::from_fn(|m| f64::from(t[m][i]));
        if months.iter().any(|v| v.is_nan()) {
            return CellReference::Neither;
        }
        match self.kind[i] {
            Kind::Land => CellReference::Land(months),
            Kind::Sea => CellReference::Sea(months),
            Kind::Neither => CellReference::Neither,
        }
    }

    /// The reference classes: the classes of the observed temperature and
    /// precipitation of each land cell.
    pub fn classes(&self) -> Vec<Option<Class>> {
        let (Some(t), Some(p)) = (
            self.field("temperature").and_then(|f| f.months()),
            self.field("precipitation").and_then(|f| f.months()),
        ) else {
            return vec![None; self.kind.len()];
        };
        (0..self.kind.len())
            .map(|i| {
                let tm: [f32; 12] = std::array::from_fn(|m| t[m][i]);
                let pm: [f32; 12] = std::array::from_fn(|m| p[m][i]);
                let whole = tm.iter().chain(&pm).all(|v| v.is_finite());
                (self.kind[i] == Kind::Land && whole).then(|| classify_daily(&tm, &pm))
            })
            .collect()
    }

    /// Reads a reference file.
    pub fn decode(bytes: &[u8]) -> Result<Reference, String> {
        let packed = bytes
            .strip_prefix(MAGIC.as_slice())
            .ok_or("not a reference file")?;
        let mut data = Vec::new();
        flate2::read::ZlibDecoder::new(packed)
            .read_to_end(&mut data)
            .map_err(|e| format!("the data does not unpack: {e}"))?;
        let mut at = 0;
        let mut take = |len: usize| -> Result<&[u8], String> {
            let part = data.get(at..at + len).ok_or("the file ends too early")?;
            at += len;
            Ok(part)
        };
        let h = u32::from_le_bytes(take(4)?.try_into().unwrap()) as usize;
        let header = std::str::from_utf8(take(h)?).map_err(|_| "the header is not UTF-8")?;

        let mut comments = Vec::new();
        let mut face_size = None;
        let mut global_mean_c = None;
        let mut ice = [[f64::NAN; 12]; 2];
        let mut specs = Vec::new();
        for (k, line) in header.lines().enumerate() {
            let error = |m: &str| format!("header line {}: {m}", k + 1);
            if line.starts_with('#') {
                comments.push(line.to_owned());
                continue;
            }
            let words: Vec<&str> = line.split_whitespace().collect();
            let number = |w: &str| w.parse::<f64>().map_err(|e| error(&e.to_string()));
            match words.as_slice() {
                [] => {}
                ["face_size", n] => {
                    face_size = Some(n.parse::<usize>().map_err(|e| error(&e.to_string()))?)
                }
                ["global_mean_c", t] => global_mean_c = Some(number(t)?),
                [
                    key @ ("ice_extent_north_km2" | "ice_extent_south_km2"),
                    values @ ..,
                ] => {
                    let months: Vec<f64> =
                        values.iter().map(|w| number(w)).collect::<Result<_, _>>()?;
                    ice[usize::from(key.contains("south"))] = months
                        .try_into()
                        .map_err(|_| error("an extent needs 12 values"))?;
                }
                ["field", key, unit, periods, scale, offset] => {
                    let periods: usize = periods.parse().map_err(|_| error("bad periods"))?;
                    if periods != 1 && periods != 12 {
                        return Err(error("a field has 1 or 12 periods"));
                    }
                    specs.push((
                        key.to_string(),
                        unit.to_string(),
                        periods,
                        number(scale)?,
                        number(offset)?,
                    ));
                }
                _ => return Err(error("unknown line")),
            }
        }
        let face_size = face_size.ok_or("no face_size")?;
        if ice.iter().flatten().any(|x| x.is_nan()) {
            return Err("no ice extent".to_owned());
        }
        let n = 6 * face_size * face_size;
        let kind = take(n)?
            .iter()
            .map(|&b| match b {
                0 => Ok(Kind::Neither),
                1 => Ok(Kind::Land),
                2 => Ok(Kind::Sea),
                _ => Err(format!("unknown kind {b}")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let beck_majority = take(n)?
            .iter()
            .map(|&b| match b {
                0 => Ok(None),
                _ => Class::from_beck_index(b)
                    .map(Some)
                    .ok_or(format!("unknown class {b}")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut fields = Vec::new();
        for (key, unit, periods, scale, offset) in specs {
            let mut planes = Vec::with_capacity(periods);
            for _ in 0..periods {
                let bytes = take(2 * n)?;
                let (low, high) = bytes.split_at(n);
                let mut q = 0i16;
                planes.push(
                    low.iter()
                        .zip(high)
                        .map(|(&l, &h)| {
                            q = q.wrapping_add(i16::from_le_bytes([l, h]));
                            if q == MISSING {
                                f32::NAN
                            } else {
                                (offset + scale * f64::from(q)) as f32
                            }
                        })
                        .collect(),
                );
            }
            fields.push(ReferenceField {
                key,
                unit,
                scale,
                offset,
                planes,
            });
        }
        if at != data.len() {
            return Err(format!("{} bytes after the last field", data.len() - at));
        }
        let grid = Grid::new(face_size);
        let centers = (0..grid.len())
            .map(|i| {
                let (lat, lon) = grid.lat_lon(i);
                (lat.to_degrees(), lon.to_degrees())
            })
            .collect();
        Ok(Reference {
            face_size,
            comments,
            global_mean_c: global_mean_c.ok_or("no global_mean_c")?,
            ice_extent_km2: ice,
            centers,
            kind,
            beck_majority,
            fields,
            points: Vec::new(),
        })
    }

    /// Writes a reference file. The values are rounded to the scale of
    /// each field.
    pub fn encode(&self) -> Vec<u8> {
        let mut header = String::new();
        for c in &self.comments {
            header += &format!("{c}\n");
        }
        header += &format!("face_size {}\n", self.face_size);
        header += &format!("global_mean_c {}\n", self.global_mean_c);
        for (half, key) in ["ice_extent_north_km2", "ice_extent_south_km2"]
            .iter()
            .enumerate()
        {
            header += key;
            for v in self.ice_extent_km2[half] {
                header += &format!(" {v}");
            }
            header += "\n";
        }
        for f in &self.fields {
            header += &format!(
                "field {} {} {} {} {}\n",
                f.key,
                f.unit,
                f.planes.len(),
                f.scale,
                f.offset
            );
        }
        let mut data = Vec::new();
        data.extend_from_slice(&(header.len() as u32).to_le_bytes());
        data.extend_from_slice(header.as_bytes());
        data.extend(self.kind.iter().map(|k| match k {
            Kind::Neither => 0u8,
            Kind::Land => 1,
            Kind::Sea => 2,
        }));
        data.extend(
            self.beck_majority
                .iter()
                .map(|c| c.map_or(0, |c| c.beck_index())),
        );
        for f in &self.fields {
            for plane in &f.planes {
                let mut last = 0i16;
                let d: Vec<[u8; 2]> = plane
                    .iter()
                    .map(|&v| {
                        let q = if v.is_nan() {
                            MISSING
                        } else {
                            ((f64::from(v) - f.offset) / f.scale)
                                .round()
                                .clamp(-32767.0, 32767.0) as i16
                        };
                        let d = q.wrapping_sub(last);
                        last = q;
                        d.to_le_bytes()
                    })
                    .collect();
                data.extend(d.iter().map(|b| b[0]));
                data.extend(d.iter().map(|b| b[1]));
            }
        }
        let mut out = MAGIC.to_vec();
        let mut z = flate2::write::ZlibEncoder::new(&mut out, flate2::Compression::best());
        z.write_all(&data).expect("writing to memory works");
        z.finish().expect("writing to memory works");
        out
    }
}
