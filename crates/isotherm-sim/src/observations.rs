//! The checks of the Earth preset against observations.
//!
//! `scripts/isotherm-data/observations.py` averages the observations onto
//! the cells of the grid of the CI job and writes the reference file. Each
//! row of a cell holds the twelve monthly means of the surface air
//! temperature over its land, from the climatology of Beck et al. (2023),
//! or over its sea, from ERA5. The same script writes the yearly mean and
//! the mean height of each land point of the 1° climatology.

use isotherm_fields::{Field, Period};
use vale_terrain::math::lonlat_to_dir;

use crate::{Fine, Grid};

/// The reference values of the grid of the CI job.
const EARTH_32: &str = include_str!("../data/observations/earth-32.txt");

/// The reference values of the land points of the 1° climatology.
const EARTH_POINTS: &str = include_str!("../data/observations/earth-points.txt");

/// The last value of each check, which a run must not make worse.
const LAST: &str = include_str!("../data/observations/last.txt");

/// The face size of the grid of the CI job.
pub const OBSERVATION_FACE_SIZE: usize = 32;

/// The width of a band of latitude of the zonal means, in degrees.
const BAND_DEG: f64 = 10.0;

/// The phase of the work. The CI job holds each check of this phase or an
/// earlier one to its target.
pub const PHASE: u8 = 2;

/// The share of a cell under ice that counts toward the ice extent.
const EXTENT_COVER: f64 = 0.15;

/// The southern limit of the land checks, in degrees, so that Antarctica
/// is not in them.
const ANTARCTICA_DEG: f64 = -60.0;

/// The observed monthly means of a cell.
#[derive(Clone, Debug, PartialEq)]
pub enum CellReference {
    /// The surface air temperature over the land of the cell, in °C, at
    /// the mean height of the land.
    Land([f64; 12]),
    /// The surface air temperature over the sea of the cell, in °C.
    Sea([f64; 12]),
    /// A cell that is neither half land nor half sea in the observations.
    Neither,
}

/// The observations on the cells of one grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub face_size: usize,
    /// The yearly global mean of the surface air temperature, in °C.
    pub global_mean_c: f64,
    /// The sea-ice extent of each month on this grid, in km²: the area of
    /// the cells with at least 15 % ice. The northern hemisphere first.
    pub ice_extent_km2: [[f64; 12]; 2],
    /// The latitude and the longitude of each cell center, in degrees.
    pub centers: Vec<(f64, f64)>,
    pub cells: Vec<CellReference>,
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
}

/// Reads a file of points: rows `point LAT LON HEIGHT_M YEAR_C`. Lines that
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
        let [lat, lon, height_m, year_c] = numbers[..] else {
            return Err(error());
        };
        points.push(PointReference {
            lat,
            lon,
            height_m,
            year_c,
        });
    }
    Ok(points)
}

impl Reference {
    /// The reference of the Earth preset on the grid of the CI job.
    pub fn earth() -> Reference {
        let mut reference =
            Reference::parse(EARTH_32).expect("the reference file of the Earth reads");
        reference.points = parse_points(EARTH_POINTS).expect("the points of the Earth read");
        reference
    }

    /// Reads a reference file. Lines that start with `#` are comments.
    pub fn parse(text: &str) -> Result<Reference, String> {
        let mut face_size = None;
        let mut global_mean_c = None;
        let mut ice = [[f64::NAN; 12]; 2];
        let mut centers = Vec::new();
        let mut cells = Vec::new();
        for (k, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let error = |m: &str| format!("line {}: {m}", k + 1);
            let mut words = line.split_whitespace();
            let key = words.next().unwrap_or_default();
            let numbers: Vec<f64> = words
                .map(|w| w.parse::<f64>().map_err(|e| error(&e.to_string())))
                .collect::<Result<_, _>>()?;
            match (key, numbers.as_slice()) {
                ("face_size", [n]) => face_size = Some(*n as usize),
                ("global_mean_c", [t]) => global_mean_c = Some(*t),
                ("ice_extent_north_km2", values) | ("ice_extent_south_km2", values) => {
                    let months: [f64; 12] = values
                        .try_into()
                        .map_err(|_| error("an extent needs 12 values"))?;
                    ice[usize::from(key.contains("south"))] = months;
                }
                ("land" | "sea" | "neither", [i, lat, lon, rest @ ..]) => {
                    if *i as usize != cells.len() {
                        return Err(error("the cells are not in order"));
                    }
                    centers.push((*lat, *lon));
                    let months = || -> Result<[f64; 12], String> {
                        rest.try_into().map_err(|_| error("a cell needs 12 values"))
                    };
                    cells.push(match key {
                        "land" => CellReference::Land(months()?),
                        "sea" => CellReference::Sea(months()?),
                        _ => CellReference::Neither,
                    });
                }
                _ => return Err(error("unknown line")),
            }
        }
        let face_size = face_size.ok_or("no face_size")?;
        if cells.len() != 6 * face_size * face_size {
            return Err(format!("{} cells for face size {face_size}", cells.len()));
        }
        if ice.iter().flatten().any(|x| x.is_nan()) {
            return Err("no ice extent".to_owned());
        }
        Ok(Reference {
            face_size,
            global_mean_c: global_mean_c.ok_or("no global_mean_c")?,
            ice_extent_km2: ice,
            centers,
            cells,
            points: Vec::new(),
        })
    }
}

/// The monthly means of a run, on the grid of the reference.
pub struct RunMeans<'a> {
    pub grid: &'a Grid,
    /// True for each cell that is land in the model.
    pub land: &'a [bool],
    /// The surface air temperature at the height of the cell, in °C.
    pub temperature: &'a Field,
    /// The share of each cell under snow or ice.
    pub ice_cover: &'a Field,
    /// The radius of the planet, in m.
    pub radius_m: f64,
    /// The tables of the values at the resolution of the terrain, for the
    /// check of the land points.
    pub fine: Option<&'a Fine>,
}

/// One check against observations.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// The key of the check in the file of the last values.
    pub key: &'static str,
    pub name: &'static str,
    pub value: f64,
    pub unit: &'static str,
    /// The largest value that passes, or `None` for a check that only must
    /// not get worse.
    pub target: Option<f64>,
    /// The phase from which the CI job holds the check to its target.
    pub phase: u8,
}

impl Check {
    pub fn passes(&self) -> bool {
        self.target.is_none_or(|t| self.value <= t)
    }
}

/// The checks of a run of the Earth preset against observations.
pub fn checks(run: &RunMeans, reference: &Reference) -> Result<Vec<Check>, String> {
    let grid = run.grid;
    if grid.n() != reference.face_size {
        return Err(format!(
            "the observations are on a grid of {}, and the run is on a grid of {}",
            reference.face_size,
            grid.n()
        ));
    }
    let months: Vec<&[f32]> = (0..12)
        .map(|m| run.temperature.get(isotherm_fields::Period::Month(m)))
        .collect::<Option<_>>()
        .ok_or("the run has no full year")?;
    let cover: Vec<&[f32]> = (0..12)
        .map(|m| run.ice_cover.get(isotherm_fields::Period::Month(m)))
        .collect::<Option<_>>()
        .ok_or("the run has no full year")?;
    let model = |i: usize| -> [f64; 12] { std::array::from_fn(|m| f64::from(months[m][i])) };
    let lat = |i: usize| grid.lat_lon(i).0.to_degrees();

    let mut land = Vec::new();
    let mut sea = Vec::new();
    for (i, cell) in reference.cells.iter().enumerate() {
        match cell {
            CellReference::Land(obs) if run.land[i] && lat(i) > ANTARCTICA_DEG => {
                land.push((i, model(i), *obs))
            }
            CellReference::Sea(obs) if !run.land[i] => sea.push((i, model(i), *obs)),
            _ => {}
        }
    }

    let global: f64 = (0..grid.len())
        .map(|i| model(i).iter().sum::<f64>() / 12.0 * grid.area(i))
        .sum::<f64>()
        / (4.0 * std::f64::consts::PI);
    let mut out = vec![Check {
        key: "global_mean",
        name: "Error of the yearly global mean",
        value: (global - reference.global_mean_c).abs(),
        unit: "K",
        target: Some(2.0),
        phase: 2,
    }];
    out.push(Check {
        key: "land_zonal",
        name: "RMS error of the zonal mean over land, worst month",
        value: zonal_rms(grid, &land),
        unit: "K",
        target: Some(4.0),
        // The cold winters of the east coasts need the winds of tier 2.
        phase: 3,
    });
    out.push(Check {
        key: "sea_zonal",
        name: "RMS error of the zonal mean over the sea, worst month",
        value: zonal_rms(grid, &sea),
        unit: "K",
        target: Some(4.0),
        phase: 2,
    });
    out.push(Check {
        key: "land_range",
        name: "RMS error of the seasonal range over land",
        value: range_rms(grid, &land),
        unit: "K",
        target: Some(5.0),
        // The seasonal range of dry land needs the humidity and the clouds
        // of tier 2.
        phase: 3,
    });
    out.push(Check {
        key: "sea_range",
        name: "RMS error of the seasonal range over the sea",
        value: range_rms(grid, &sea),
        unit: "K",
        target: Some(5.0),
        phase: 2,
    });
    let km2 = (run.radius_m / 1000.0).powi(2);
    let mut extent = [[0.0; 12]; 2];
    for (i, _) in run.land.iter().enumerate().filter(|(_, land)| !**land) {
        let half = usize::from(lat(i) < 0.0);
        for m in 0..12 {
            if f64::from(cover[m][i]) >= EXTENT_COVER {
                extent[half][m] += grid.area(i) * km2;
            }
        }
    }
    const ICE: [[(&str, &str); 2]; 2] = [
        [
            (
                "ice_north_max",
                "Error of the northern sea-ice extent, largest month",
            ),
            (
                "ice_north_min",
                "Error of the northern sea-ice extent, smallest month",
            ),
        ],
        [
            (
                "ice_south_max",
                "Error of the southern sea-ice extent, largest month",
            ),
            (
                "ice_south_min",
                "Error of the southern sea-ice extent, smallest month",
            ),
        ],
    ];
    for half in 0..2 {
        let obs = &reference.ice_extent_km2[half];
        let largest = argmax(obs, |a, b| a > b);
        let smallest = argmax(obs, |a, b| a < b);
        for (k, m) in [largest, smallest].into_iter().enumerate() {
            out.push(Check {
                key: ICE[half][k].0,
                name: ICE[half][k].1,
                value: 100.0 * (extent[half][m] - obs[m]).abs() / obs[m],
                unit: "%",
                target: Some(30.0),
                // The summer ice of the Arctic needs the clouds of tier 2.
                phase: if ICE[half][k].0 == "ice_north_min" {
                    3
                } else {
                    2
                },
            });
        }
    }
    let (sum, weight) = land.iter().fold((0.0, 0.0), |(s, w), (i, model, obs)| {
        let e = model.iter().sum::<f64>() / 12.0 - obs.iter().sum::<f64>() / 12.0;
        (s + e * e * grid.area(*i), w + grid.area(*i))
    });
    out.push(Check {
        key: "land_cells",
        name: "RMS error of the yearly mean of each land cell",
        value: (sum / weight).sqrt(),
        unit: "K",
        target: None,
        phase: 2,
    });
    if let (Some(fine), false) = (run.fine, reference.points.is_empty()) {
        let year = run
            .temperature
            .get(Period::Year)
            .ok_or("the run has no full year")?;
        out.push(Check {
            key: "land_points",
            name: "RMS error of the yearly mean of each land point of 1°",
            value: point_rms(fine, year, &reference.points),
            unit: "K",
            target: None,
            phase: 2,
        });
    }
    Ok(out)
}

/// The RMS error of the fine yearly mean at the mean height of each land
/// point, weighted by the area of the point.
fn point_rms(fine: &Fine, year: &[f32], points: &[PointReference]) -> f64 {
    let (sum, weight) = points.iter().fold((0.0, 0.0), |(s, w), p| {
        let d = lonlat_to_dir(p.lon, p.lat);
        let model = f64::from(fine.temperature_at_height(year, d, p.height_m as f32, true));
        let area = p.lat.to_radians().cos();
        let e = model - p.year_c;
        (s + e * e * area, w + area)
    });
    (sum / weight).sqrt()
}

/// The index of the first month that wins the comparison `better`.
fn argmax(values: &[f64; 12], better: impl Fn(f64, f64) -> bool) -> usize {
    (1..12).fold(0, |best, m| {
        if better(values[m], values[best]) {
            m
        } else {
            best
        }
    })
}

/// The RMS error of the zonal means of the worst month. Each band of
/// latitude has the mean of its cells, weighted by area, and the RMS
/// weights each band by the area of its cells.
fn zonal_rms(grid: &Grid, cells: &[(usize, [f64; 12], [f64; 12])]) -> f64 {
    let bands = (180.0 / BAND_DEG) as usize;
    (0..12)
        .map(|m| {
            let mut sums = vec![[0.0; 3]; bands];
            for (i, model, obs) in cells {
                let lat = grid.lat_lon(*i).0.to_degrees();
                let b = (((lat + 90.0) / BAND_DEG) as usize).min(bands - 1);
                let w = grid.area(*i);
                sums[b][0] += w * model[m];
                sums[b][1] += w * obs[m];
                sums[b][2] += w;
            }
            let (sum, weight) =
                sums.iter()
                    .filter(|s| s[2] > 0.0)
                    .fold((0.0, 0.0), |(s, w), [a, b, c]| {
                        let e = (a - b) / c;
                        (s + e * e * c, w + c)
                    });
            (sum / weight).sqrt()
        })
        .fold(0.0, f64::max)
}

/// The RMS error of the warmest month minus the coldest month of each
/// cell, weighted by area.
fn range_rms(grid: &Grid, cells: &[(usize, [f64; 12], [f64; 12])]) -> f64 {
    let range = |v: &[f64; 12]| {
        v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min)
    };
    let (sum, weight) = cells.iter().fold((0.0, 0.0), |(s, w), (i, model, obs)| {
        let e = range(model) - range(obs);
        (s + e * e * grid.area(*i), w + grid.area(*i))
    });
    (sum / weight).sqrt()
}

/// The last value of each check, by its key.
pub fn last_values() -> Vec<(String, f64)> {
    LAST.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (key, value) = l.split_once(char::is_whitespace)?;
            Some((key.to_owned(), value.trim().parse().ok()?))
        })
        .collect()
}

/// The tolerance of the comparison with the last values. The run does not
/// change between platforms by more than rounding, but the file keeps
/// three decimals.
const LAST_TOLERANCE: f64 = 0.01;

/// The checks that miss their target, as lines of text.
pub fn misses(checks: &[Check]) -> Vec<String> {
    checks
        .iter()
        .filter(|c| c.phase <= PHASE && !c.passes())
        .map(|c| {
            format!(
                "{}: {:.2} {} misses the target of {:.2}",
                c.name,
                c.value,
                c.unit,
                c.target.unwrap_or_default()
            )
        })
        .collect()
}

/// The checks that get worse than their last value, or have no last
/// value, as lines of text.
pub fn regressions(checks: &[Check], last: &[(String, f64)]) -> Vec<String> {
    checks
        .iter()
        .filter_map(|c| match last.iter().find(|(k, _)| k == c.key) {
            Some((_, v)) if c.value > v + LAST_TOLERANCE => Some(format!(
                "{}: {:.3} {} is worse than the last value, {v:.3}",
                c.name, c.value, c.unit
            )),
            Some(_) => None,
            None => Some(format!("{}: no last value", c.key)),
        })
        .collect()
}

/// The checks as a table of text, one line for each check.
pub fn report(checks: &[Check]) -> String {
    checks
        .iter()
        .map(|c| {
            let target = c.target.map_or("no worse".to_owned(), |t| {
                format!("≤ {t:.1} {}, phase {}", c.unit, c.phase)
            });
            let mark = match (c.passes(), c.phase <= PHASE) {
                (true, _) => "pass",
                (false, true) => "FAIL",
                (false, false) => "miss",
            };
            format!(
                "{mark}  {:<58} {:>7.3} {:<2} ({target})  {}",
                c.name, c.value, c.unit, c.key
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
