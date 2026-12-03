//! Where the outputs of a run differ from the observations: the errors of
//! each output by region and season, the cells with the largest errors,
//! and files of the values of each cell.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use isotherm_fields::{Output, Period};

use super::checks::{Cells, LatLonBox, PAIRS, Pair, REGIONS, pair};
use super::reference::{Kind, Reference};
use super::{RunMeans, koppen};

/// The count of cells in the list of the worst cells of each output.
pub const WORST_CELLS: usize = 10;

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const DJF: [usize; 3] = [11, 0, 1];
const JJA: [usize; 3] = [5, 6, 7];

/// A region of the diagnosis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub name: &'static str,
    pub area: LatLonBox,
    /// Only the cells of this kind, or all cells.
    pub kind: Option<Kind>,
    /// The limits of the mean height of the land of a cell, in m.
    pub min_height_m: Option<f64>,
    pub max_height_m: Option<f64>,
}

impl Region {
    /// True if the region holds a cell at `lat` and `lon`, in degrees, of
    /// the kind `kind`, at the height `height_m`.
    pub fn selects(&self, lat: f64, lon: f64, kind: Kind, height_m: f64) -> bool {
        self.area.contains(lat, lon)
            && self.kind.is_none_or(|k| k == kind)
            && self.min_height_m.is_none_or(|h| height_m >= h)
            && self.max_height_m.is_none_or(|h| height_m <= h)
    }
}

const fn region(
    name: &'static str,
    south: f64,
    north: f64,
    west: f64,
    east: f64,
    kind: Kind,
) -> Region {
    within(name, area(south, north, west, east), kind)
}

const fn within(name: &'static str, area: LatLonBox, kind: Kind) -> Region {
    Region {
        name,
        area,
        kind: Some(kind),
        min_height_m: None,
        max_height_m: None,
    }
}

const fn high(name: &'static str, area: LatLonBox, min_height_m: f64) -> Region {
    Region {
        name,
        area,
        kind: Some(Kind::Land),
        min_height_m: Some(min_height_m),
        max_height_m: None,
    }
}

const fn area(south: f64, north: f64, west: f64, east: f64) -> LatLonBox {
    LatLonBox {
        south,
        north,
        west,
        east,
    }
}

const LAND: Kind = Kind::Land;
const SEA: Kind = Kind::Sea;

/// The regions of the diagnosis. The regions of the bias of the
/// precipitation use the boxes of [`REGIONS`].
pub const DIAGNOSIS_REGIONS: [Region; 28] = [
    high("Tibetan plateau", area(27.0, 40.0, 75.0, 105.0), 3000.0),
    high("Andes", area(-45.0, 10.0, -80.0, -60.0), 1500.0),
    high("Rockies", area(30.0, 60.0, -125.0, -100.0), 1500.0),
    region("Greenland", 60.0, 84.0, -75.0, -10.0, LAND),
    region("Siberia", 50.0, 75.0, 60.0, 140.0, LAND),
    region("Canada", 50.0, 70.0, -130.0, -60.0, LAND),
    region("Eastern North America", 25.0, 50.0, -100.0, -65.0, LAND),
    region("Europe", 35.0, 60.0, -10.0, 40.0, LAND),
    within("Sahara", REGIONS[0].2, LAND),
    region("Sahel", 10.0, 18.0, -15.0, 35.0, LAND),
    within("Arabia", REGIONS[1].2, LAND),
    within("India", REGIONS[4].2, LAND),
    region("Eastern China", 22.0, 42.0, 105.0, 122.0, LAND),
    within("Central Asia", REGIONS[5].2, LAND),
    within("Amazon", REGIONS[3].2, LAND),
    region("Congo", -5.0, 5.0, 10.0, 30.0, LAND),
    region("Southern Africa", -35.0, -15.0, 12.0, 35.0, LAND),
    within("Australian interior", REGIONS[2].2, LAND),
    region("North Atlantic", 30.0, 60.0, -60.0, -10.0, SEA),
    region("Gulf Stream", 33.0, 45.0, -75.0, -50.0, SEA),
    region("Kuroshio", 28.0, 40.0, 125.0, 155.0, SEA),
    region("North Pacific", 30.0, 60.0, 160.0, -130.0, SEA),
    region("Eastern tropical Pacific", -10.0, 10.0, -140.0, -80.0, SEA),
    region("Western tropical Pacific", -10.0, 10.0, 120.0, 170.0, SEA),
    region("Tropical Atlantic", -10.0, 10.0, -40.0, 10.0, SEA),
    region("Tropical Indian Ocean", -10.0, 10.0, 50.0, 100.0, SEA),
    region("Arctic Ocean", 70.0, 90.0, -180.0, 180.0, SEA),
    region("Southern Ocean", -90.0, -50.0, -180.0, 180.0, SEA),
];

/// The errors of one output in one region. Each mean has one value for
/// each component, area-weighted, of the model minus the observation. A
/// yearly output has NaN in DJF and JJA.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionStats {
    pub region: &'static str,
    pub kind: Option<Kind>,
    pub cells: usize,
    pub djf: Vec<f64>,
    pub jja: Vec<f64>,
    pub year: Vec<f64>,
    /// The area-weighted RMS of the error of each period: of the
    /// difference of a scalar, or the length of the difference of a vector.
    pub rms: f64,
}

/// One cell of the list of the worst cells of an output.
#[derive(Clone, Debug, PartialEq)]
pub struct WorstCell {
    pub index: usize,
    pub lat: f64,
    pub lon: f64,
    pub kind: Kind,
    pub height_m: f64,
    /// The yearly means of each component.
    pub model_year: Vec<f64>,
    pub obs_year: Vec<f64>,
    /// The RMS of the error of each period.
    pub rms: f64,
    /// The month of the largest error, with the values of each component
    /// in it. `None` for a yearly output.
    pub month: Option<usize>,
    pub model_month: Vec<f64>,
    pub obs_month: Vec<f64>,
}

/// The diagnosis of one output.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputDiagnosis {
    pub key: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub vector: bool,
    pub monthly: bool,
    pub regions: Vec<RegionStats>,
    pub worst: Vec<WorstCell>,
    /// Why the output has no diagnosis.
    pub note: Option<String>,
}

/// The diagnosis of each output of [`PAIRS`].
pub fn diagnose(run: &RunMeans, reference: &Reference) -> Result<Vec<OutputDiagnosis>, String> {
    let c = Cells::new(run, reference)?;
    Ok(PAIRS
        .iter()
        .map(|&key| match pair(&c, key) {
            Ok(p) => diagnose_pair(&c, &p),
            Err(note) => OutputDiagnosis {
                key,
                name: key,
                unit: "",
                vector: false,
                monthly: false,
                regions: Vec::new(),
                worst: Vec::new(),
                note: Some(note),
            },
        })
        .collect())
}

/// The kind of a compared cell.
fn kind_of(c: &Cells, i: usize) -> Kind {
    if c.land[i] { Kind::Land } else { Kind::Sea }
}

fn diagnose_pair(c: &Cells, p: &Pair) -> OutputDiagnosis {
    let compared = c.compared(p);
    let regions = DIAGNOSIS_REGIONS
        .iter()
        .filter_map(|r| {
            let cells: Vec<usize> = (0..compared.len())
                .filter(|&i| {
                    compared[i] && r.selects(c.lat[i], c.lon[i], kind_of(c, i), c.run.height_m[i])
                })
                .collect();
            region_stats(r, p, &cells, &c.area)
        })
        .collect();
    let cells: Vec<usize> = (0..compared.len()).filter(|&i| compared[i]).collect();
    let worst = worst_cells(p, &cells, WORST_CELLS)
        .into_iter()
        .map(|(i, rms)| worst_cell(c, p, i, rms))
        .collect();
    OutputDiagnosis {
        key: p.key,
        name: p.name,
        unit: p.unit,
        vector: p.vector(),
        monthly: p.periods() == 12,
        regions,
        worst,
        note: None,
    }
}

/// The weighted mean of `value(period, cell)` over `periods` and `cells`,
/// with NaN left out. NaN with no value.
fn weighted(
    cells: &[usize],
    area: &[f64],
    periods: &[usize],
    value: impl Fn(usize, usize) -> f64,
) -> f64 {
    let (mut sum, mut weight) = (0.0, 0.0);
    for &i in cells {
        for &k in periods {
            let v = value(k, i);
            if v.is_finite() {
                sum += area[i] * v;
                weight += area[i];
            }
        }
    }
    if weight > 0.0 { sum / weight } else { f64::NAN }
}

/// The stats of `p` over `cells` of the region, or `None` if no cell has
/// a value.
fn region_stats(r: &Region, p: &Pair, cells: &[usize], area: &[f64]) -> Option<RegionStats> {
    let all: Vec<usize> = (0..p.periods()).collect();
    let cells: Vec<usize> = cells
        .iter()
        .copied()
        .filter(|&i| all.iter().any(|&k| p.error(k, i).is_finite()))
        .collect();
    if cells.is_empty() {
        return None;
    }
    let means = |periods: &[usize]| -> Vec<f64> {
        (0..p.model.len())
            .map(|comp| weighted(&cells, area, periods, |k, i| p.diff(comp, k, i)))
            .collect()
    };
    let seasonal = |periods: &[usize]| {
        if p.periods() == 12 {
            means(periods)
        } else {
            vec![f64::NAN; p.model.len()]
        }
    };
    Some(RegionStats {
        region: r.name,
        kind: r.kind,
        cells: cells.len(),
        djf: seasonal(&DJF),
        jja: seasonal(&JJA),
        year: means(&all),
        rms: weighted(&cells, area, &all, |k, i| p.error(k, i).powi(2)).sqrt(),
    })
}

/// The RMS of the error of each period of a cell, or NaN with no value.
fn cell_rms(p: &Pair, i: usize) -> f64 {
    let e: Vec<f64> = (0..p.periods())
        .map(|k| p.error(k, i))
        .filter(|e| e.is_finite())
        .collect();
    if e.is_empty() {
        f64::NAN
    } else {
        (e.iter().map(|e| e * e).sum::<f64>() / e.len() as f64).sqrt()
    }
}

/// The `count` cells of `cells` with the largest RMS error, the largest
/// first, with their RMS errors.
pub(super) fn worst_cells(p: &Pair, cells: &[usize], count: usize) -> Vec<(usize, f64)> {
    let mut all: Vec<(usize, f64)> = cells
        .iter()
        .map(|&i| (i, cell_rms(p, i)))
        .filter(|(_, e)| e.is_finite())
        .collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    all.truncate(count);
    all
}

/// The mean of the finite values, or NaN.
fn finite_mean(values: impl Iterator<Item = f64>) -> f64 {
    let (sum, n) = values
        .filter(|v| v.is_finite())
        .fold((0.0, 0), |(s, n), v| (s + v, n + 1));
    if n > 0 { sum / n as f64 } else { f64::NAN }
}

fn worst_cell(c: &Cells, p: &Pair, i: usize, rms: f64) -> WorstCell {
    let comps = 0..p.model.len();
    let year = |v: &Vec<Vec<Vec<f64>>>| -> Vec<f64> {
        comps
            .clone()
            .map(|comp| finite_mean(v[comp].iter().map(|plane| plane[i])))
            .collect()
    };
    let month = (p.periods() == 12).then(|| {
        (0..12)
            .filter(|&k| p.error(k, i).is_finite())
            .max_by(|&a, &b| p.error(a, i).abs().total_cmp(&p.error(b, i).abs()))
            .unwrap_or(0)
    });
    let at = |v: &Vec<Vec<Vec<f64>>>| -> Vec<f64> {
        month.map_or_else(Vec::new, |k| {
            comps.clone().map(|comp| v[comp][k][i]).collect()
        })
    };
    WorstCell {
        index: i,
        lat: c.lat[i],
        lon: c.lon[i],
        kind: kind_of(c, i),
        height_m: c.run.height_m[i],
        model_year: year(&p.model),
        obs_year: year(&p.obs),
        rms,
        month,
        model_month: at(&p.model),
        obs_month: at(&p.obs),
    }
}

fn kind_name(kind: Option<Kind>) -> &'static str {
    match kind {
        None => "any",
        Some(Kind::Land) => "land",
        Some(Kind::Sea) => "sea",
        Some(Kind::Neither) => "neither",
    }
}

/// The values of the components, as `east/north` for a vector.
fn values(v: &[f64], signed: bool) -> String {
    v.iter()
        .map(|x| {
            if x.is_nan() {
                "—".to_owned()
            } else if signed {
                format!("{x:+.2}")
            } else {
                format!("{x:.2}")
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The unit of the values and of the errors of an output.
fn units(unit: &str) -> String {
    match unit {
        "°C" => "values in °C, errors in K".to_owned(),
        "1" => "cloud fraction".to_owned(),
        u => u.to_owned(),
    }
}

/// The diagnosis as text: for each output, the errors by region, then the
/// worst cells.
pub fn diagnose_report(outputs: &[OutputDiagnosis]) -> String {
    let mut s = String::new();
    for d in outputs {
        if let Some(note) = &d.note {
            let _ = writeln!(s, "{}: {note}\n", d.key);
            continue;
        }
        let parts = if d.vector { " (east/north)" } else { "" };
        let what = if d.monthly {
            "mean error of DJF, JJA, and the year, RMS of the monthly error"
        } else {
            "mean error of the year, RMS of the yearly error"
        };
        let _ = writeln!(s, "{}, {}{parts}: {what}", d.name, units(d.unit));
        let w = if d.vector { 13 } else { 7 };
        let _ = writeln!(
            s,
            "  {:<25} {:<4} {:>5} {:>w$} {:>w$} {:>w$} {:>7}",
            "region", "kind", "cells", "DJF", "JJA", "year", "RMS"
        );
        for r in &d.regions {
            let _ = writeln!(
                s,
                "  {:<25} {:<4} {:>5} {:>w$} {:>w$} {:>w$} {:>7.2}",
                r.region,
                kind_name(r.kind),
                r.cells,
                values(&r.djf, true),
                values(&r.jja, true),
                values(&r.year, true),
                r.rms
            );
        }
        let rms = if d.monthly {
            "RMS of the monthly error"
        } else {
            "yearly error"
        };
        let _ = writeln!(s, "  Worst cells, by the {rms}:");
        let _ = writeln!(
            s,
            "  {:>7} {:>6} {:>7} {:<4} {:>6} {:>w$} {:>w$} {:>7}{}",
            "cell",
            "lat",
            "lon",
            "kind",
            "height",
            "model",
            "obs",
            "RMS",
            if d.monthly {
                format!(" {:<5} {:>w$} {:>w$}", "month", "model", "obs")
            } else {
                String::new()
            }
        );
        for c in &d.worst {
            let month = match c.month {
                Some(k) => format!(
                    " {:<5} {:>w$} {:>w$}",
                    MONTHS[k],
                    values(&c.model_month, false),
                    values(&c.obs_month, false)
                ),
                None => String::new(),
            };
            let _ = writeln!(
                s,
                "  {:>7} {:>+6.1} {:>+7.1} {:<4} {:>6.0} {:>w$} {:>w$} {:>7.2}{month}",
                c.index,
                c.lat,
                c.lon,
                kind_name(Some(c.kind)),
                c.height_m,
                values(&c.model_year, false),
                values(&c.obs_year, false),
                c.rms
            );
        }
        s.push('\n');
    }
    s.trim_end().to_owned()
}

/// The bands of the absolute latitude of the table of the speeds, in
/// degrees.
pub const SPEED_BANDS: [(f64, f64); 3] = [(0.0, 5.0), (5.0, 20.0), (20.0, 60.0)];

/// The classes of cells of the table of the speeds.
pub const SPEED_CLASSES: [&str; 4] = ["sea near land", "land near sea", "open sea", "inland"];

/// The speeds in one class of cells and one band of latitude. A mean is
/// area-weighted. The speeds of the wind are of the monthly mean wind vector.
#[derive(Clone, Debug, PartialEq)]
pub struct SpeedRow {
    pub class: &'static str,
    pub band: (f64, f64),
    /// The cells that have a wind in the model and in the observations.
    pub wind_cells: usize,
    /// The mean wind speed of the 12 months, in the model and in ERA5, and
    /// the largest monthly speed of the model, in m/s.
    pub wind_model: f64,
    pub wind_obs: f64,
    pub wind_max: f64,
    /// The sea cells that have a yearly current in the model and in the
    /// drifter data. Zero for a class of land.
    pub current_cells: usize,
    /// The mean speed of the yearly current in the model and in the drifter
    /// data, and the largest speed of the model, in m/s.
    pub current_model: f64,
    pub current_obs: f64,
    pub current_max: f64,
}

/// A class of a cell: sea or land, and next to the other or not. Uses the
/// land of the model.
fn speed_class(c: &Cells, i: usize) -> usize {
    let land = c.run.land[i];
    let near = c
        .run
        .grid
        .edges(i)
        .iter()
        .any(|e| c.run.land[e.neighbor as usize] != land);
    match (land, near) {
        (false, true) => 0,
        (true, true) => 1,
        (false, false) => 2,
        (true, false) => 3,
    }
}

/// The accumulator of a mean speed.
#[derive(Clone, Copy)]
struct Mean {
    sum: f64,
    weight: f64,
}

impl Mean {
    fn add(&mut self, w: f64, v: f64) {
        self.sum += w * v;
        self.weight += w;
    }

    fn get(self) -> f64 {
        if self.weight > 0.0 {
            self.sum / self.weight
        } else {
            f64::NAN
        }
    }
}

fn speed(u: f32, v: f32) -> f64 {
    f64::from(u).hypot(f64::from(v))
}

/// The speeds of the winds and of the currents in the classes of cells,
/// by band of latitude. The currents are on the grid of the run.
pub fn speeds(run: &RunMeans, reference: &Reference) -> Result<Vec<SpeedRow>, String> {
    let c = Cells::new(run, reference)?;
    let months = |key: &str| {
        reference
            .field(key)
            .and_then(|f| f.months())
            .ok_or_else(|| format!("the reference has no monthly {key}"))
    };
    let year = |key: &str| {
        reference
            .field(key)
            .map(|f| f.year())
            .ok_or_else(|| format!("the reference has no {key}"))
    };
    let (u, v) = (
        run.months(Output::WindEast)?,
        run.months(Output::WindNorth)?,
    );
    let (uo, vo) = (months("wind_east")?, months("wind_north")?);
    let (ce, cn) = (
        run.year(Output::CurrentEast)?,
        run.year(Output::CurrentNorth)?,
    );
    let (ceo, cno) = (year("current_east")?, year("current_north")?);
    let mut rows = Vec::new();
    for (class, name) in SPEED_CLASSES.iter().enumerate() {
        for &band in &SPEED_BANDS {
            let (mut wm, mut wo, mut cm, mut co) = (
                Mean {
                    sum: 0.0,
                    weight: 0.0,
                },
                Mean {
                    sum: 0.0,
                    weight: 0.0,
                },
                Mean {
                    sum: 0.0,
                    weight: 0.0,
                },
                Mean {
                    sum: 0.0,
                    weight: 0.0,
                },
            );
            let (mut wind_cells, mut current_cells) = (0, 0);
            let (mut wind_max, mut current_max) = (f64::NAN, f64::NAN);
            for i in 0..c.lat.len() {
                let lat = c.lat[i].abs();
                let last = band.1 == SPEED_BANDS[SPEED_BANDS.len() - 1].1;
                if lat < band.0 || lat > band.1 || (lat == band.1 && !last) {
                    continue;
                }
                if speed_class(&c, i) != class {
                    continue;
                }
                let m: Vec<f64> = (0..12).map(|k| speed(u[k][i], v[k][i])).collect();
                let o: Vec<f64> = (0..12).map(|k| speed(uo[k][i], vo[k][i])).collect();
                if m.iter().chain(&o).all(|x| x.is_finite()) {
                    wind_cells += 1;
                    let a = c.area[i];
                    wm.add(a, m.iter().sum::<f64>() / 12.0);
                    wo.add(a, o.iter().sum::<f64>() / 12.0);
                    wind_max = m.iter().copied().fold(wind_max, f64::max);
                }
                if class == 0 || class == 2 {
                    let (m, o) = (speed(ce[i], cn[i]), speed(ceo[i], cno[i]));
                    if m.is_finite() && o.is_finite() {
                        current_cells += 1;
                        cm.add(c.area[i], m);
                        co.add(c.area[i], o);
                        current_max = f64::max(current_max, m);
                    }
                }
            }
            rows.push(SpeedRow {
                class: name,
                band,
                wind_cells,
                wind_model: wm.get(),
                wind_obs: wo.get(),
                wind_max,
                current_cells,
                current_model: cm.get(),
                current_obs: co.get(),
                current_max,
            });
        }
    }
    Ok(rows)
}

/// The table of the speeds as text.
pub fn speeds_report(rows: &[SpeedRow]) -> String {
    let mut s = String::from(
        "Speeds of the wind (monthly mean vector, 12 months) and of the current (year), in m/s\n",
    );
    let _ = writeln!(
        s,
        "  {:<14} {:<7} {:>5} {:>6} {:>6} {:>6} {:>5} {:>6} {:>6} {:>6}",
        "class", "lat", "cells", "wind", "ERA5", "max", "cells", "curr", "drift", "max"
    );
    for r in rows {
        let _ = writeln!(
            s,
            "  {:<14} {:<7} {:>5} {:>6.2} {:>6.2} {:>6.2} {:>5} {:>6.3} {:>6.3} {:>6.3}",
            r.class,
            format!("{}-{}", r.band.0, r.band.1),
            r.wind_cells,
            r.wind_model,
            r.wind_obs,
            r.wind_max,
            r.current_cells,
            r.current_model,
            r.current_obs,
            r.current_max
        );
    }
    s.trim_end().to_owned()
}

/// The table of the speeds as the text of a TSV file.
pub fn speeds_tsv(rows: &[SpeedRow]) -> String {
    let mut s = String::from(
        "class\tlat_min\tlat_max\twind_cells\twind_model\twind_era5\twind_model_max\t\
         current_cells\tcurrent_model\tcurrent_drifters\tcurrent_model_max\n",
    );
    for r in rows {
        let _ = writeln!(
            s,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            r.class,
            r.band.0,
            r.band.1,
            r.wind_cells,
            num(r.wind_model),
            num(r.wind_obs),
            num(r.wind_max),
            r.current_cells,
            num(r.current_model),
            num(r.current_obs),
            num(r.current_max)
        );
    }
    s
}

/// A value with 3 decimals, or `nan`.
fn num(v: f64) -> String {
    if v.is_finite() {
        format!("{v:.3}")
    } else {
        "nan".to_owned()
    }
}

/// The columns `<prefix>_<period>` of each component of a pair.
fn columns(prefix: &str, vector: bool, monthly: bool) -> Vec<String> {
    let comps: &[&str] = if vector { &["_east", "_north"] } else { &[""] };
    let periods: Vec<&str> = if monthly {
        MONTHS.to_vec()
    } else {
        vec!["year"]
    };
    comps
        .iter()
        .flat_map(|c| periods.iter().map(move |p| format!("{prefix}{c}_{p}")))
        .collect()
}

fn write_file(dir: &Path, name: &str, text: &str) -> Result<PathBuf, String> {
    let path = dir.join(name);
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// The text of the file of a pair: one row for each cell that its checks
/// compare.
fn pair_text(c: &Cells, p: &Pair) -> String {
    let monthly = p.periods() == 12;
    let mut head = vec!["cell", "lat", "lon", "kind", "height_m"]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    head.extend(columns("model", p.vector(), monthly));
    head.extend(columns("obs", p.vector(), monthly));
    let mut s = head.join("\t") + "\n";
    let compared = c.compared(p);
    for i in (0..compared.len()).filter(|&i| compared[i]) {
        let mut row = vec![
            i.to_string(),
            num(c.lat[i]),
            num(c.lon[i]),
            kind_name(Some(kind_of(c, i))).to_owned(),
            num(c.run.height_m[i]),
        ];
        for v in [&p.model, &p.obs] {
            for comp in v {
                row.extend(comp.iter().map(|plane| num(plane[i])));
            }
        }
        s += &row.join("\t");
        s.push('\n');
    }
    s
}

/// Writes one file `compare-<key>.tsv` for each output of [`PAIRS`] to
/// `dir`, with the model and the observed values of each cell that the
/// checks of the output compare. Gives the paths of the files.
pub fn write_cells(
    dir: &Path,
    run: &RunMeans,
    reference: &Reference,
) -> Result<Vec<PathBuf>, String> {
    let c = Cells::new(run, reference)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut out = Vec::new();
    for key in PAIRS {
        if let Ok(p) = pair(&c, key) {
            out.push(write_file(
                dir,
                &format!("compare-{key}.tsv"),
                &pair_text(&c, &p),
            )?);
        }
    }
    Ok(out)
}

fn reference_kind(kind: Kind) -> &'static str {
    kind_name(Some(kind))
}

/// Writes the outputs of the run and the fields of the reference for each
/// cell of the grid to `dir`: `model-<output>.tsv`, `reference-<key>.tsv`,
/// `reference-cells.tsv` with the kind and the class of each cell in the
/// observations, and `classes.tsv` with the classes of each land cell.
/// Gives the paths of the files.
pub fn write_grid(
    dir: &Path,
    run: &RunMeans,
    reference: &Reference,
) -> Result<Vec<PathBuf>, String> {
    let c = Cells::new(run, reference)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let n = c.area.len();
    let place = |i: usize| [i.to_string(), num(c.lat[i]), num(c.lon[i])];
    let mut out = Vec::new();
    let mut months_head: Vec<String> = MONTHS.iter().map(|m| (*m).to_owned()).collect();
    months_head.push("year".to_owned());
    for (output, field) in &run.fields {
        let mut s = format!(
            "cell\tlat\tlon\tkind\theight_m\t{}\n",
            months_head.join("\t")
        );
        let planes: Vec<Option<&[f32]>> = (0..12)
            .map(|m| field.get(Period::Month(m)))
            .chain([field.get(Period::Year)])
            .collect();
        for i in 0..n {
            let mut row = place(i).to_vec();
            row.push(if run.land[i] { "land" } else { "sea" }.to_owned());
            row.push(num(run.height_m[i]));
            row.extend(
                planes
                    .iter()
                    .map(|p| p.map_or(f64::NAN, |p| f64::from(p[i])))
                    .map(num),
            );
            s += &row.join("\t");
            s.push('\n');
        }
        out.push(write_file(dir, &format!("model-{}.tsv", output.key()), &s)?);
    }
    for field in &reference.fields {
        let monthly = field.planes.len() == 12;
        let head = if monthly {
            months_head.join("\t")
        } else {
            "year".to_owned()
        };
        let mut s = format!("cell\tlat\tlon\tkind\t{head}\n");
        let year = field.year();
        for i in 0..n {
            let mut row = place(i).to_vec();
            row.push(reference_kind(reference.kind[i]).to_owned());
            if monthly {
                row.extend(field.planes.iter().map(|p| num(f64::from(p[i]))));
            }
            row.push(num(f64::from(year[i])));
            s += &row.join("\t");
            s.push('\n');
        }
        out.push(write_file(
            dir,
            &format!("reference-{}.tsv", field.key),
            &s,
        )?);
    }
    let code = |class: Option<isotherm_classify::Class>| class.map_or("-", |c| c.code());
    let classes = reference.classes();
    let mut s = "cell\tlat\tlon\tkind\treference_class\tbeck_majority\n".to_owned();
    for (i, &class) in classes.iter().enumerate() {
        let mut row = place(i).to_vec();
        row.push(reference_kind(reference.kind[i]).to_owned());
        row.push(code(class).to_owned());
        row.push(code(reference.beck_majority.get(i).copied().flatten()).to_owned());
        s += &row.join("\t");
        s.push('\n');
    }
    out.push(write_file(dir, "reference-cells.tsv", &s)?);
    if let Ok(score) = koppen(run, reference) {
        let mut s =
            "cell\tlat\tlon\theight_m\tmodel_class\treference_class\tbeck_majority\n".to_owned();
        for i in (0..n).filter(|&i| score.classes[i].is_some()) {
            let mut row = place(i).to_vec();
            row.push(num(run.height_m[i]));
            row.push(code(score.classes[i]).to_owned());
            row.push(code(classes[i]).to_owned());
            row.push(code(reference.beck_majority.get(i).copied().flatten()).to_owned());
            s += &row.join("\t");
            s.push('\n');
        }
        out.push(write_file(dir, "classes.tsv", &s)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Region {
        *DIAGNOSIS_REGIONS.iter().find(|r| r.name == name).unwrap()
    }

    #[test]
    fn a_region_across_the_antimeridian_holds_both_sides() {
        let r = named("North Pacific");
        assert!(r.selects(40.0, 170.0, Kind::Sea, 0.0));
        assert!(r.selects(40.0, -140.0, Kind::Sea, 0.0));
        assert!(!r.selects(40.0, -120.0, Kind::Sea, 0.0));
        assert!(!r.selects(40.0, 150.0, Kind::Sea, 0.0));
        assert!(!r.selects(40.0, 170.0, Kind::Land, 0.0));
    }

    #[test]
    fn a_region_filters_by_height_and_kind() {
        let r = named("Tibetan plateau");
        assert!(r.selects(33.0, 90.0, Kind::Land, 4500.0));
        assert!(!r.selects(33.0, 90.0, Kind::Land, 2500.0));
        assert!(!r.selects(33.0, 90.0, Kind::Sea, 4500.0));
        let arctic = named("Arctic Ocean");
        assert!(arctic.selects(80.0, -179.0, Kind::Sea, 0.0));
        assert!(!arctic.selects(80.0, 10.0, Kind::Land, 0.0));
        assert!(!arctic.selects(60.0, 10.0, Kind::Sea, 0.0));
        // The precipitation regions share their boxes.
        assert_eq!(named("Sahara").area, REGIONS[0].2);
    }

    fn pair_of(model: Vec<f64>, obs: Vec<f64>) -> Pair {
        Pair {
            key: "t",
            name: "T",
            unit: "K",
            model: vec![vec![model]],
            obs: vec![vec![obs]],
            land: true,
            sea: true,
        }
    }

    #[test]
    fn the_worst_cells_come_largest_first() {
        let p = pair_of(vec![1.0, -5.0, 3.0, f64::NAN, 0.5], vec![0.0; 5]);
        let worst = worst_cells(&p, &[0, 1, 2, 3, 4], 3);
        assert_eq!(worst.iter().map(|w| w.0).collect::<Vec<_>>(), vec![1, 2, 0]);
        assert_eq!(worst[0].1, 5.0);
    }

    #[test]
    fn the_region_stats_weight_by_area() {
        let p = pair_of(vec![1.0, 3.0, 9.0], vec![0.0; 3]);
        let r = named("Europe");
        let s = region_stats(&r, &p, &[0, 1], &[1.0, 3.0, 1.0]).unwrap();
        assert_eq!(s.cells, 2);
        assert!((s.year[0] - 2.5).abs() < 1e-12);
        assert!((s.rms - 7.0_f64.sqrt()).abs() < 1e-12);
        assert!(s.djf[0].is_nan());
        assert!(region_stats(&r, &p, &[], &[1.0; 3]).is_none());
    }
}
