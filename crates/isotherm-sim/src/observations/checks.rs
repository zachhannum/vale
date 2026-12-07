//! The checks of a run against the reference of its grid.

use isotherm_fields::Output;

use super::reference::{Kind, Reference};
use super::stats::{
    mean, peak_latitude, rms, sign_change_latitude, vector_correlation, zonal_means,
};
use super::{ANTARCTICA_DEG, Check, Goal, RunMeans, stats};
use crate::grid::Grid;

mod regions;

/// The width of a band of latitude of the checks of the latitude of a
/// feature, in degrees. A grid with cells wider than this uses the width
/// of a cell.
const FINE_BAND_DEG: f64 = 2.0;

/// The share of a cell under ice that counts toward the ice extent.
const EXTENT_COVER: f64 = 0.15;

/// The volumetric soil water of the ERA5 soil at the field capacity, in
/// m³/m³. The check of the soil water scales the observed soil water by
/// the bucket of the model divided by this value.
pub const SOIL_FIELD_CAPACITY: f64 = 0.35;

/// The share of the yearly precipitation in one half of the year above
/// which the precipitation falls in that half.
const HALF_YEAR_SHARE: f64 = 0.7;

/// The days of each month of a year of 365 days.
const MONTH_DAYS: [f64; 12] = [
    31.0, 28.0, 31.0, 30.0, 31.0, 30.0, 31.0, 31.0, 30.0, 31.0, 30.0, 31.0,
];

/// The first phase of the checks of tier 2.
const TIER2: u8 = 3;

const LOWER: Goal = Goal::NoWorse {
    higher_better: false,
};
const HIGHER: Goal = Goal::NoWorse {
    higher_better: true,
};

/// A box of latitude and longitude, in degrees. A box with `west > east`
/// crosses the antimeridian.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LatLonBox {
    pub south: f64,
    pub north: f64,
    pub west: f64,
    pub east: f64,
}

impl LatLonBox {
    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        let lon_in = if self.west <= self.east {
            (self.west..=self.east).contains(&lon)
        } else {
            lon >= self.west || lon <= self.east
        };
        (self.south..=self.north).contains(&lat) && lon_in
    }
}

pub(super) const fn bx(south: f64, north: f64, west: f64, east: f64) -> LatLonBox {
    LatLonBox {
        south,
        north,
        west,
        east,
    }
}

/// The yearly precipitation below which land is dry, in mm.
const DRY_MM: f64 = 10.0;

/// The regions of the bias of the precipitation over land: key, name, box.
pub const REGIONS: [(&str, &str, LatLonBox); 6] = [
    (
        "precip_bias_sahara",
        "Bias of the yearly precipitation of the Sahara",
        bx(15.0, 30.0, -15.0, 35.0),
    ),
    (
        "precip_bias_arabia",
        "Bias of the yearly precipitation of Arabia",
        bx(15.0, 30.0, 35.0, 60.0),
    ),
    (
        "precip_bias_australia",
        "Bias of the yearly precipitation of the Australian interior",
        bx(-30.0, -20.0, 120.0, 145.0),
    ),
    (
        "precip_bias_amazon",
        "Bias of the yearly precipitation of the Amazon",
        bx(-10.0, 5.0, -75.0, -50.0),
    ),
    (
        "precip_bias_india",
        "Bias of the yearly precipitation of the Indian monsoon",
        bx(8.0, 28.0, 70.0, 90.0),
    ),
    (
        "precip_bias_central_asia",
        "Bias of the yearly precipitation of the dry middle latitudes of Asia",
        bx(35.0, 50.0, 55.0, 110.0),
    ),
];

/// The western boundary current and the interior of each basin: key,
/// name, current, interior.
pub const BASINS: [(&str, &str, LatLonBox, LatLonBox); 5] = [
    (
        "wbc_north_atlantic",
        "Speed of the Gulf Stream over the interior, factor",
        bx(25.0, 40.0, -82.0, -65.0),
        bx(20.0, 40.0, -60.0, -30.0),
    ),
    (
        "wbc_north_pacific",
        "Speed of the Kuroshio over the interior, factor",
        bx(25.0, 40.0, 125.0, 150.0),
        bx(15.0, 40.0, 170.0, -140.0),
    ),
    (
        "wbc_south_atlantic",
        "Speed of the Brazil Current over the interior, factor",
        bx(-40.0, -20.0, -55.0, -35.0),
        bx(-35.0, -15.0, -30.0, 0.0),
    ),
    (
        "wbc_indian",
        "Speed of the Agulhas Current over the interior, factor",
        bx(-40.0, -25.0, 25.0, 40.0),
        bx(-35.0, -15.0, 60.0, 100.0),
    ),
    (
        "wbc_south_pacific",
        "Speed of the East Australian Current over the interior, factor",
        bx(-38.0, -25.0, 150.0, 160.0),
        bx(-35.0, -15.0, 180.0, -120.0),
    ),
];

/// The cells of a run and of its reference.
pub(super) struct Cells<'a> {
    pub(super) run: &'a RunMeans<'a>,
    pub(super) reference: &'a Reference,
    pub(super) lat: Vec<f64>,
    pub(super) lon: Vec<f64>,
    pub(super) area: Vec<f64>,
    /// Land in the model and in the observations, without Antarctica.
    pub(super) land: Vec<bool>,
    /// Sea in the model and in the observations.
    pub(super) sea: Vec<bool>,
}

pub(super) type Plane = Vec<f64>;

fn wide(v: &[f32]) -> Plane {
    v.iter().map(|&x| f64::from(x)).collect()
}

fn months_wide(m: [&[f32]; 12]) -> [Plane; 12] {
    m.map(wide)
}

/// The mean of the months `months` of each cell.
fn mean_of(m: &[Plane; 12], months: &[usize]) -> Plane {
    (0..m[0].len())
        .map(|i| months.iter().map(|&k| m[k][i]).sum::<f64>() / months.len() as f64)
        .collect()
}

/// The mean of the twelve months, as in the yearly mean of a field.
fn year_of(m: &[Plane; 12]) -> Plane {
    (0..m[0].len())
        .map(|i| (0..12).map(|k| m[k][i]).sum::<f64>() / 12.0)
        .collect()
}

impl<'a> Cells<'a> {
    pub(super) fn new(
        run: &'a RunMeans<'a>,
        reference: &'a Reference,
    ) -> Result<Cells<'a>, String> {
        let grid = run.grid;
        if grid.n() != reference.face_size {
            return Err(format!(
                "the observations are on a grid of {}, and the run is on a grid of {}",
                reference.face_size,
                grid.n()
            ));
        }
        let n = grid.len();
        let (lat, lon): (Vec<f64>, Vec<f64>) = (0..n)
            .map(|i| {
                let (a, b) = grid.lat_lon(i);
                (a.to_degrees(), b.to_degrees())
            })
            .unzip();
        let land = (0..n)
            .map(|i| run.land[i] && reference.kind[i] == Kind::Land && lat[i] > ANTARCTICA_DEG)
            .collect();
        let sea = (0..n)
            .map(|i| !run.land[i] && reference.kind[i] == Kind::Sea)
            .collect();
        Ok(Cells {
            run,
            reference,
            lat,
            lon,
            area: grid.areas().to_vec(),
            land,
            sea,
        })
    }
}

impl Cells<'_> {
    fn weights(&self, mask: &[bool]) -> Vec<f64> {
        mask.iter()
            .zip(&self.area)
            .map(|(&m, &a)| if m { a } else { 0.0 })
            .collect()
    }

    fn all(&self) -> Vec<f64> {
        self.area.clone()
    }

    fn model(&self, output: Output) -> Result<[Plane; 12], String> {
        Ok(months_wide(self.run.months(output)?))
    }

    fn model_year(&self, output: Output) -> Result<Plane, String> {
        Ok(wide(self.run.year(output)?))
    }

    fn obs(&self, key: &str) -> Result<[Plane; 12], String> {
        self.reference
            .field(key)
            .and_then(|f| f.months())
            .map(months_wide)
            .ok_or_else(|| format!("the reference has no monthly {key}"))
    }

    fn obs_year(&self, key: &str) -> Result<Plane, String> {
        self.reference
            .field(key)
            .map(|f| wide(&f.year()))
            .ok_or_else(|| format!("the reference has no {key}"))
    }

    /// The RMS over the cells and the periods of `error(period, cell)`.
    fn cell_rms(
        &self,
        w: &[f64],
        periods: usize,
        error: impl Fn(usize, usize) -> f64,
    ) -> Result<f64, String> {
        let mut weights = Vec::with_capacity(periods * w.len());
        let mut errors = Vec::with_capacity(periods * w.len());
        for m in 0..periods {
            for (i, &wi) in w.iter().enumerate() {
                weights.push(wi);
                errors.push(error(m, i));
            }
        }
        rms(&weights, &errors).ok_or_else(no_cells)
    }

    /// The RMS error of `pair` over the cells of `mask`.
    fn pair_rms(&self, pair: &Pair, mask: &[bool]) -> Result<f64, String> {
        self.cell_rms(&self.weights(mask), pair.periods(), |k, i| pair.error(k, i))
    }

    fn zonal(&self, w: &[f64], values: &[f64], band: f64) -> Vec<stats::Band> {
        zonal_means(&self.lat, w, values, band)
    }

    fn fine_band(&self) -> f64 {
        FINE_BAND_DEG.max(90.0 / self.run.grid.n() as f64)
    }

    /// The cells that the checks of `pair` compare.
    pub(super) fn compared(&self, pair: &Pair) -> Vec<bool> {
        (0..self.area.len())
            .map(|i| (pair.land && self.land[i]) || (pair.sea && self.sea[i]))
            .collect()
    }
}

fn no_cells() -> String {
    "no cells".to_owned()
}

/// The model and the observed values of one output, as the checks of each
/// cell compare them.
pub struct Pair {
    pub key: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    /// The model value of each component (one, or east and north), of each
    /// period (twelve months, or the year), of each cell.
    pub model: Vec<Vec<Plane>>,
    /// The observed values, in the same order. NaN where there is none.
    pub obs: Vec<Vec<Plane>>,
    /// True if the checks compare the land cells.
    pub land: bool,
    /// True if the checks compare the sea cells.
    pub sea: bool,
}

impl Pair {
    /// 12 for monthly values, 1 for yearly values.
    pub fn periods(&self) -> usize {
        self.model[0].len()
    }

    pub fn vector(&self) -> bool {
        self.model.len() == 2
    }

    /// The model minus the observation of one component.
    pub fn diff(&self, component: usize, period: usize, cell: usize) -> f64 {
        self.model[component][period][cell] - self.obs[component][period][cell]
    }

    /// The error of a cell in a period: the difference of a scalar, or the
    /// length of the difference of a vector.
    pub fn error(&self, period: usize, cell: usize) -> f64 {
        if self.vector() {
            self.diff(0, period, cell).hypot(self.diff(1, period, cell))
        } else {
            self.diff(0, period, cell)
        }
    }
}

/// The keys of the pairs of [`pair`], in the order of the report.
pub const PAIRS: [&str; 11] = [
    "temperature",
    "precipitation",
    "pressure",
    "wind",
    "cloud_cover",
    "sea_surface_temperature",
    "dew_point",
    "snowfall",
    "soil_water",
    "runoff",
    "current",
];

/// The model and the observed values of the output `key` of [`PAIRS`].
pub(super) fn pair(c: &Cells, key: &str) -> Result<Pair, String> {
    let months = |p: [Plane; 12]| Vec::from(p);
    let scalar = |key, name, unit, output, obs: &str, scale: f64, sea: bool| {
        let mut o = c.obs(obs)?;
        if scale != 1.0 {
            for v in o.iter_mut().flatten() {
                *v *= scale;
            }
        }
        Ok(Pair {
            key,
            name,
            unit,
            model: vec![months(c.model(output)?)],
            obs: vec![months(o)],
            land: true,
            sea,
        })
    };
    let soil = crate::Params::earth().field_capacity_kg / SOIL_FIELD_CAPACITY;
    match key {
        "temperature" => scalar(
            "temperature",
            "Temperature",
            "°C",
            Output::Temperature,
            "temperature",
            1.0,
            true,
        ),
        "precipitation" => scalar(
            "precipitation",
            "Precipitation",
            "mm/day",
            Output::Precipitation,
            "precipitation",
            1.0,
            true,
        ),
        "pressure" => scalar(
            "pressure",
            "Sea-level pressure",
            "hPa",
            Output::Pressure,
            "pressure",
            1.0,
            true,
        ),
        "cloud_cover" => scalar(
            "cloud_cover",
            "Cloud cover",
            "1",
            Output::CloudCover,
            "cloud_cover",
            1.0,
            true,
        ),
        "sea_surface_temperature" => {
            let mut p = scalar(
                "sea_surface_temperature",
                "Sea surface temperature",
                "°C",
                Output::SeaSurfaceTemperature,
                "sea_surface_temperature",
                1.0,
                true,
            )?;
            p.land = false;
            Ok(p)
        }
        "snowfall" => scalar(
            "snowfall",
            "Snowfall",
            "mm/day",
            Output::Snowfall,
            "snowfall",
            1.0,
            true,
        ),
        "soil_water" => scalar(
            "soil_water",
            "Soil water, approximate",
            "kg/m²",
            Output::SoilWater,
            "soil_water",
            soil,
            false,
        ),
        "runoff" => scalar(
            "runoff",
            "Runoff, approximate",
            "mm/day",
            Output::Runoff,
            "runoff",
            1.0,
            false,
        ),
        "dew_point" => {
            let (q, p) = (c.model(Output::Humidity)?, c.model(Output::Pressure)?);
            let model: Vec<Plane> = (0..12)
                .map(|k| {
                    q[k].iter()
                        .zip(&p[k])
                        .map(|(&q, &p)| crate::derived::dew_point_c(q, p * 100.0))
                        .collect()
                })
                .collect();
            Ok(Pair {
                key: "dew_point",
                name: "Dew point",
                unit: "°C",
                model: vec![model],
                obs: vec![months(c.obs("dew_point")?)],
                land: true,
                sea: true,
            })
        }
        "wind" => Ok(Pair {
            key: "wind",
            name: "Wind vector",
            unit: "m/s",
            model: vec![
                months(c.model(Output::WindEast)?),
                months(c.model(Output::WindNorth)?),
            ],
            obs: vec![months(c.obs("wind_east")?), months(c.obs("wind_north")?)],
            land: true,
            sea: true,
        }),
        "current" => Ok(Pair {
            key: "current",
            name: "Yearly surface current",
            unit: "m/s",
            model: vec![
                vec![c.model_year(Output::CurrentEast)?],
                vec![c.model_year(Output::CurrentNorth)?],
            ],
            obs: vec![
                vec![c.obs_year("current_east")?],
                vec![c.obs_year("current_north")?],
            ],
            land: false,
            sea: true,
        }),
        _ => Err(format!("no pair {key}")),
    }
}

/// The checks of a run of the Earth preset against observations. A check
/// that the run or the reference cannot give has no value and a note.
pub fn checks(run: &RunMeans, reference: &Reference) -> Result<Vec<Check>, String> {
    let c = Cells::new(run, reference)?;
    let mut out = temperature_checks(&c);
    out.extend(ice_checks(&c));
    out.extend(temperature_cell_checks(&c));
    out.extend(cell_checks(&c));
    out.extend(precipitation_checks(&c));
    out.extend(circulation_checks(&c));
    out.extend(current_checks(&c));
    out.extend(regions::regional_checks(&c));
    Ok(out)
}

fn temperature_checks(c: &Cells) -> Vec<Check> {
    let model = c.model(Output::Temperature);
    let obs = c.obs("temperature");
    let global = model.as_ref().map_err(Clone::clone).map(|m| {
        let year = year_of(m);
        mean(&c.all(), &year).unwrap_or(f64::NAN)
    });
    let mut out = vec![Check::new(
        "global_mean",
        "Error of the yearly global mean",
        "K",
        Goal::AtMost(2.0),
        2,
        global.map(|g| (g - c.reference.global_mean_c).abs()),
    )];
    let pair = || -> Result<(&[Plane; 12], &[Plane; 12]), String> {
        Ok((
            model.as_ref().map_err(Clone::clone)?,
            obs.as_ref().map_err(Clone::clone)?,
        ))
    };
    let range = |mask: &[bool]| -> Result<f64, String> {
        let (m, o) = pair()?;
        let span = |p: &[Plane; 12], i: usize| {
            let v = (0..12).map(|k| p[k][i]);
            v.clone().fold(f64::MIN, f64::max) - v.fold(f64::MAX, f64::min)
        };
        let e: Vec<f64> = (0..m[0].len()).map(|i| span(m, i) - span(o, i)).collect();
        rms(&c.weights(mask), &e).ok_or_else(no_cells)
    };
    out.push(Check::new(
        "land_range",
        "RMS error of the seasonal range over land",
        "K",
        Goal::AtMost(5.0),
        // The seasonal range of dry land needs the humidity and the clouds
        // of tier 2.
        3,
        range(&c.land),
    ));
    out.push(Check::new(
        "sea_range",
        "RMS error of the seasonal range over the sea",
        "K",
        Goal::AtMost(5.0),
        2,
        range(&c.sea),
    ));
    out
}

fn ice_checks(c: &Cells) -> Vec<Check> {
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
    let cover = c.run.months(Output::IceCover);
    let km2 = (c.run.radius_m / 1000.0).powi(2);
    let mut extent = [[0.0; 12]; 2];
    if let Ok(cover) = &cover {
        for i in (0..c.area.len()).filter(|&i| !c.run.land[i]) {
            let half = usize::from(c.lat[i] < 0.0);
            for m in 0..12 {
                if f64::from(cover[m][i]) >= EXTENT_COVER {
                    extent[half][m] += c.area[i] * km2;
                }
            }
        }
    }
    let mut out = Vec::new();
    for half in 0..2 {
        let obs = &c.reference.ice_extent_km2[half];
        let largest = argmax(obs, |a, b| a > b);
        let smallest = argmax(obs, |a, b| a < b);
        for (k, m) in [largest, smallest].into_iter().enumerate() {
            let (key, name) = ICE[half][k];
            out.push(Check::new(
                key,
                name,
                "%",
                Goal::AtMost(30.0),
                // The summer ice of the Arctic needs the clouds of tier 2.
                if key == "ice_north_min" { 3 } else { 2 },
                cover
                    .as_ref()
                    .map_err(Clone::clone)
                    .map(|_| 100.0 * (extent[half][m] - obs[m]).abs() / obs[m]),
            ));
        }
    }
    out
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

fn temperature_cell_checks(c: &Cells) -> Vec<Check> {
    let model = c.model(Output::Temperature);
    let obs = c.obs("temperature");
    let year = || -> Result<f64, String> {
        let m = year_of(model.as_ref().map_err(Clone::clone)?);
        let o = year_of(obs.as_ref().map_err(Clone::clone)?);
        let e: Vec<f64> = m.iter().zip(&o).map(|(a, b)| a - b).collect();
        rms(&c.weights(&c.land), &e).ok_or_else(no_cells)
    };
    let temperature = pair(c, "temperature");
    let monthly = |mask: &[bool]| c.pair_rms(temperature.as_ref().map_err(Clone::clone)?, mask);
    let mut out = vec![
        Check::new(
            "land_cells",
            "RMS error of the yearly mean of each land cell",
            "K",
            Goal::AtMost(3.0),
            2,
            year(),
        ),
        Check::new(
            "land_cells_month",
            "RMS error of the monthly temperature of each land cell",
            "K",
            Goal::AtMost(4.0),
            TIER2,
            monthly(&c.land),
        ),
        Check::new(
            "sea_cells",
            "RMS error of the monthly temperature of each sea cell",
            "K",
            Goal::AtMost(2.5),
            TIER2,
            monthly(&c.sea),
        ),
    ];
    if !c.reference.points.is_empty() {
        out.extend(super::finished::point_checks(c.run, &c.reference.points));
    }
    out
}

/// The RMS errors of the monthly values of each cell of the outputs other
/// than the temperature.
fn cell_checks(c: &Cells) -> Vec<Check> {
    let pairs: Vec<(&str, Result<Pair, String>)> = PAIRS.iter().map(|&k| (k, pair(c, k))).collect();
    let rms_of = |key: &str, mask: &[bool]| {
        let p = &pairs.iter().find(|(k, _)| *k == key).unwrap().1;
        c.pair_rms(p.as_ref().map_err(Clone::clone)?, mask)
    };
    let (land, sea) = (&c.land, &c.sea);
    vec![
        Check::new(
            "precip_land_cells",
            "RMS error of the monthly precipitation of each land cell",
            "mm/day",
            Goal::AtMost(2.5),
            TIER2,
            rms_of("precipitation", land),
        ),
        Check::new(
            "precip_sea_cells",
            "RMS error of the monthly precipitation of each sea cell",
            "mm/day",
            Goal::AtMost(2.0),
            TIER2,
            rms_of("precipitation", sea),
        ),
        Check::new(
            "pressure_land_cells",
            "RMS error of the monthly sea-level pressure of each land cell",
            "hPa",
            Goal::AtMost(4.0),
            TIER2,
            rms_of("pressure", land),
        ),
        Check::new(
            "pressure_sea_cells",
            "RMS error of the monthly sea-level pressure of each sea cell",
            "hPa",
            Goal::AtMost(4.0),
            TIER2,
            rms_of("pressure", sea),
        ),
        Check::new(
            "wind_land_cells",
            "RMS error of the monthly wind vector of each land cell",
            "m/s",
            Goal::AtMost(2.0),
            TIER2,
            rms_of("wind", land),
        ),
        Check::new(
            "wind_sea_cells",
            "RMS error of the monthly wind vector of each sea cell",
            "m/s",
            Goal::AtMost(2.5),
            TIER2,
            rms_of("wind", sea),
        ),
        Check::new(
            "cloud_land_cells",
            "RMS error of the monthly cloud cover of each land cell",
            "",
            Goal::AtMost(0.15),
            TIER2,
            rms_of("cloud_cover", land),
        ),
        Check::new(
            "cloud_sea_cells",
            "RMS error of the monthly cloud cover of each sea cell",
            "",
            Goal::AtMost(0.15),
            TIER2,
            rms_of("cloud_cover", sea),
        ),
        Check::new(
            "sst_cells",
            "RMS error of the monthly sea surface temperature of each cell",
            "K",
            Goal::AtMost(2.0),
            TIER2,
            rms_of("sea_surface_temperature", sea),
        ),
        Check::new(
            "dew_point_land_cells",
            "RMS error of the monthly dew point of each land cell",
            "K",
            Goal::AtMost(5.0),
            TIER2,
            rms_of("dew_point", land),
        ),
        Check::new(
            "dew_point_sea_cells",
            "RMS error of the monthly dew point of each sea cell",
            "K",
            Goal::AtMost(4.0),
            TIER2,
            rms_of("dew_point", sea),
        ),
        Check::new(
            "snowfall_land_cells",
            "RMS error of the monthly snowfall of each land cell",
            "mm/day",
            LOWER,
            TIER2,
            rms_of("snowfall", land),
        ),
        Check::new(
            "snowfall_sea_cells",
            "RMS error of the monthly snowfall of each sea cell",
            "mm/day",
            LOWER,
            TIER2,
            rms_of("snowfall", sea),
        ),
        Check::new(
            "soil_water_cells",
            "RMS error of the monthly soil water of each land cell, approximate",
            "kg/m²",
            LOWER,
            TIER2,
            rms_of("soil_water", land),
        ),
        Check::new(
            "runoff_cells",
            "RMS error of the monthly runoff of each land cell, approximate",
            "mm/day",
            LOWER,
            TIER2,
            rms_of("runoff", land),
        ),
    ]
}

/// The share of the yearly precipitation in April to September, or NaN.
fn summer_share(p: &[Plane; 12], i: usize) -> f64 {
    let total: f64 = (0..12).map(|k| p[k][i] * MONTH_DAYS[k]).sum();
    let summer: f64 = (3..9).map(|k| p[k][i] * MONTH_DAYS[k]).sum();
    if total > 0.0 {
        summer / total
    } else {
        f64::NAN
    }
}

/// The half of the year in which more than 70 % of the precipitation
/// falls: 1 for April to September, −1 for October to March, 0 for
/// neither, and NaN with no data.
fn wet_half(share: f64) -> f64 {
    if share.is_nan() {
        f64::NAN
    } else if share > HALF_YEAR_SHARE {
        1.0
    } else if share < 1.0 - HALF_YEAR_SHARE {
        -1.0
    } else {
        0.0
    }
}

fn precipitation_checks(c: &Cells) -> Vec<Check> {
    let model = c.model(Output::Precipitation);
    let obs = c.obs("precipitation");
    let pair = || -> Result<(&[Plane; 12], &[Plane; 12]), String> {
        Ok((
            model.as_ref().map_err(Clone::clone)?,
            obs.as_ref().map_err(Clone::clone)?,
        ))
    };
    let mut out = Vec::new();
    for (key, name, area) in REGIONS {
        let bias = || -> Result<(f64, String), String> {
            let (m, o) = pair()?;
            let w: Vec<f64> = (0..c.area.len())
                .map(|i| {
                    if c.land[i] && area.contains(c.lat[i], c.lon[i]) {
                        c.area[i]
                    } else {
                        0.0
                    }
                })
                .collect();
            let monthly: Vec<f64> = (0..12)
                .map(|k| {
                    let d: Vec<f64> = m[k].iter().zip(&o[k]).map(|(a, b)| a - b).collect();
                    mean(&w, &d).ok_or_else(no_cells)
                })
                .collect::<Result<_, _>>()?;
            let year = monthly.iter().sum::<f64>() / 12.0;
            let note = monthly
                .iter()
                .map(|b| format!("{b:+.2}"))
                .collect::<Vec<_>>()
                .join(" ");
            Ok((year.abs(), format!("bias of each month: {note}")))
        };
        let result = bias();
        let mut check = Check::new(
            key,
            name,
            "mm/day",
            LOWER,
            TIER2,
            result.as_ref().map(|r| r.0).map_err(Clone::clone),
        );
        if let Ok((_, note)) = result {
            check.note = note;
        }
        out.push(check);
    }
    for (key, name, month) in [
        (
            "precip_peak_jan",
            "Error of the latitude of the tropical rain peak, January",
            0,
        ),
        (
            "precip_peak_jul",
            "Error of the latitude of the tropical rain peak, July",
            6,
        ),
    ] {
        let error = || -> Result<f64, String> {
            let (m, o) = pair()?;
            let w: Vec<f64> = (0..c.area.len())
                .map(|i| {
                    if o[month][i].is_finite() {
                        c.area[i]
                    } else {
                        0.0
                    }
                })
                .collect();
            let band = c.fine_band();
            let peak = |p: &Plane| peak_latitude(&c.zonal(&w, p, band), -30.0, 30.0);
            Ok(
                (peak(&m[month]).ok_or_else(no_cells)? - peak(&o[month]).ok_or_else(no_cells)?)
                    .abs(),
            )
        };
        out.push(Check::new(
            key,
            name,
            "°",
            Goal::AtMost(5.0),
            TIER2,
            error(),
        ));
    }
    let pattern = || -> Result<f64, String> {
        let (m, o) = pair()?;
        stats::pattern_correlation(&c.weights(&c.land), &year_of(m), &year_of(o))
            .ok_or_else(no_cells)
    };
    out.push(Check::new(
        "precip_land_pattern",
        "Pattern correlation of the yearly precipitation over land",
        "",
        Goal::AtLeast(0.6),
        TIER2,
        pattern(),
    ));
    // The rain of all cells, land and sea, in the year and in two seasons.
    const YEAR: &[usize] = &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
    for (months, rms_key, rms_name, pattern_key, pattern_name) in [
        (
            YEAR,
            "precip_cells_year",
            "RMS error of the yearly precipitation of each cell",
            "precip_pattern_year",
            "Pattern correlation of the yearly precipitation of all cells",
        ),
        (
            &[5, 6, 7][..],
            "precip_cells_jja",
            "RMS error of the precipitation of June to August of each cell",
            "precip_pattern_jja",
            "Pattern correlation of the precipitation of June to August of all cells",
        ),
        (
            &[11, 0, 1][..],
            "precip_cells_djf",
            "RMS error of the precipitation of December to February of each cell",
            "precip_pattern_djf",
            "Pattern correlation of the precipitation of December to February of all cells",
        ),
    ] {
        let both = || -> Result<(Plane, Plane), String> {
            let (m, o) = pair()?;
            Ok((mean_of(m, months), mean_of(o, months)))
        };
        let error = || -> Result<f64, String> {
            let (m, o) = both()?;
            let e: Vec<f64> = m.iter().zip(&o).map(|(m, o)| m - o).collect();
            stats::rms(&c.all(), &e).ok_or_else(no_cells)
        };
        out.push(Check::new(
            rms_key,
            rms_name,
            "mm/day",
            LOWER,
            TIER2,
            error(),
        ));
        let pattern = || -> Result<f64, String> {
            let (m, o) = both()?;
            stats::pattern_correlation(&c.all(), &m, &o).ok_or_else(no_cells)
        };
        out.push(Check::new(
            pattern_key,
            pattern_name,
            "",
            HIGHER,
            TIER2,
            pattern(),
        ));
    }
    let dry = || -> Result<(f64, String), String> {
        let (m, o) = pair()?;
        let (m, o) = (year_of(m), year_of(o));
        let w: Vec<f64> = (0..c.area.len())
            .map(|i| {
                if c.land[i] && o[i].is_finite() && m[i].is_finite() {
                    c.area[i]
                } else {
                    0.0
                }
            })
            .collect();
        let share = |p: &[f64]| {
            let dry: Vec<f64> = p
                .iter()
                .map(|v| if v * 365.0 < DRY_MM { 100.0 } else { 0.0 })
                .collect();
            mean(&w, &dry).ok_or_else(no_cells)
        };
        let (a, b) = (share(&m)?, share(&o)?);
        let note = format!("model {a:.2} %, observed {b:.2} %");
        if a == 0.0 && b == 0.0 {
            return Ok((1.0, note));
        }
        // A share of 0 counts as the share of the smallest land cell, the
        // least dry land that the grid shows.
        let total: f64 = w.iter().sum();
        let cell = w
            .iter()
            .filter(|&&v| v > 0.0)
            .fold(f64::INFINITY, |x, &v| x.min(v));
        let least = 100.0 * cell / total;
        let (a, b) = (a.max(least), b.max(least));
        Ok(((a / b).max(b / a), note))
    };
    let result = dry();
    let mut check = Check::new(
        "precip_dry_land",
        "Factor of the share of the land below 10 mm a year",
        "×",
        Goal::AtMost(2.0),
        TIER2,
        result.as_ref().map(|r| r.0).map_err(Clone::clone),
    );
    if let Ok((_, note)) = result {
        check.note = note;
    }
    out.push(check);
    let season = || -> Result<f64, String> {
        let (m, o) = pair()?;
        let w = c.weights(&c.land);
        let same: Vec<f64> = (0..c.area.len())
            .map(|i| {
                let (a, b) = (wet_half(summer_share(m, i)), wet_half(summer_share(o, i)));
                if a.is_nan() || b.is_nan() {
                    f64::NAN
                } else if a == b {
                    100.0
                } else {
                    0.0
                }
            })
            .collect();
        mean(&w, &same).ok_or_else(no_cells)
    };
    out.push(Check::new(
        "precip_land_season",
        "Share of land cells whose wet half of the year is observed",
        "%",
        Goal::AtLeast(70.0),
        TIER2,
        season(),
    ));
    out
}

fn circulation_checks(c: &Cells) -> Vec<Check> {
    let band = c.fine_band();
    let mut out = Vec::new();
    let pressure = |north: bool| -> Result<f64, String> {
        let (m, o) = (c.model_year(Output::Pressure)?, c.obs_year("pressure")?);
        let w: Vec<f64> = (0..c.area.len())
            .map(|i| if o[i].is_finite() { c.area[i] } else { 0.0 })
            .collect();
        let (lo, hi) = if north { (15.0, 45.0) } else { (-45.0, -15.0) };
        let high = |p: &Plane| peak_latitude(&c.zonal(&w, p, band), lo, hi).ok_or_else(no_cells);
        Ok((high(&m)? - high(&o)?).abs())
    };
    out.push(Check::new(
        "pressure_high_north",
        "Error of the latitude of the subtropical high, north",
        "°",
        Goal::AtMost(5.0),
        TIER2,
        pressure(true),
    ));
    out.push(Check::new(
        "pressure_high_south",
        "Error of the latitude of the subtropical high, south",
        "°",
        Goal::AtMost(5.0),
        TIER2,
        pressure(false),
    ));
    let sign = |north: bool| -> Result<f64, String> {
        let (m, o) = (c.model_year(Output::WindEast)?, c.obs_year("wind_east")?);
        let w: Vec<f64> = (0..c.area.len())
            .map(|i| if o[i].is_finite() { c.area[i] } else { 0.0 })
            .collect();
        let (from, to) = if north { (15.0, 50.0) } else { (-15.0, -50.0) };
        let cross =
            |p: &Plane| sign_change_latitude(&c.zonal(&w, p, band), from, to).ok_or_else(no_cells);
        Ok((cross(&m)? - cross(&o)?).abs())
    };
    out.push(Check::new(
        "wind_sign_north",
        "Error of the latitude of the edge of the trade winds, north",
        "°",
        Goal::AtMost(5.0),
        TIER2,
        sign(true),
    ));
    out.push(Check::new(
        "wind_sign_south",
        "Error of the latitude of the edge of the trade winds, south",
        "°",
        Goal::AtMost(5.0),
        TIER2,
        sign(false),
    ));
    let pattern = || -> Result<f64, String> {
        let (u, v) = (c.model(Output::WindEast)?, c.model(Output::WindNorth)?);
        let (uo, vo) = (c.obs("wind_east")?, c.obs("wind_north")?);
        let w = c.all();
        (0..12)
            .map(|k| vector_correlation(&w, (&u[k], &v[k]), (&uo[k], &vo[k])))
            .collect::<Option<Vec<f64>>>()
            .map(|v| v.into_iter().fold(f64::MAX, f64::min))
            .ok_or_else(no_cells)
    };
    out.push(Check::new(
        "wind_pattern",
        "Pattern correlation of the vector wind, worst month",
        "",
        Goal::AtLeast(0.7),
        TIER2,
        pattern(),
    ));
    let sst = || -> Result<f64, String> {
        let m = c.model_year(Output::SeaSurfaceTemperature)?;
        let o = c.obs_year("sea_surface_temperature")?;
        let e: Vec<f64> = m.iter().zip(&o).map(|(a, b)| a - b).collect();
        rms(&c.weights(&c.sea), &e).ok_or_else(no_cells)
    };
    out.push(Check::new(
        "sst_year",
        "RMS error of the yearly sea surface temperature of each cell",
        "K",
        Goal::AtMost(2.5),
        TIER2,
        sst(),
    ));
    out
}

/// The mean speed of the yearly current over the cells of `w`.
fn mean_speed(w: &[f64], u: &[f64], v: &[f64]) -> Option<f64> {
    let speed: Vec<f64> = u.iter().zip(v).map(|(a, b)| a.hypot(*b)).collect();
    mean(w, &speed)
}

/// The largest grid on which the checks compare the currents. A cell of a
/// finer grid holds few hours of drifter data, so the checks of a finer grid
/// compare the area means over the cells of this grid.
pub const CURRENT_FACE_SIZE: usize = 64;

/// The yearly currents of the sea cells with drifter data, on the grid of
/// the checks of the currents.
pub(super) struct Currents {
    /// The model east, model north, observed east, and observed north.
    pub(super) fields: [Plane; 4],
    /// The area of the sea cells with drifter data in each cell.
    pub(super) weight: Vec<f64>,
    pub(super) lat: Vec<f64>,
    pub(super) lon: Vec<f64>,
}

impl Currents {
    pub(super) fn new(c: &Cells) -> Result<Currents, String> {
        let fine = [
            c.model_year(Output::CurrentEast)?,
            c.model_year(Output::CurrentNorth)?,
            c.obs_year("current_east")?,
            c.obs_year("current_north")?,
        ];
        let weight: Vec<f64> = (0..c.area.len())
            .map(|i| {
                let ok = c.sea[i] && fine.iter().all(|f| f[i].is_finite());
                if ok { c.area[i] } else { 0.0 }
            })
            .collect();
        let grid = c.run.grid;
        if grid.n() <= CURRENT_FACE_SIZE {
            return Ok(Currents {
                fields: fine,
                weight,
                lat: c.lat.clone(),
                lon: c.lon.clone(),
            });
        }
        let coarse = Grid::new(CURRENT_FACE_SIZE);
        let mut fields = [(); 4].map(|_| vec![0.0; coarse.len()]);
        let mut sum = vec![0.0; coarse.len()];
        for (i, &w) in weight.iter().enumerate() {
            if w > 0.0 {
                let k = coarse.cell_of(grid.center(i));
                sum[k] += w;
                for (f, v) in fields.iter_mut().zip(&fine) {
                    f[k] += w * v[i];
                }
            }
        }
        for (k, &s) in sum.iter().enumerate() {
            for f in &mut fields {
                f[k] = if s > 0.0 { f[k] / s } else { f64::NAN };
            }
        }
        let (lat, lon) = (0..coarse.len())
            .map(|k| {
                let (a, b) = coarse.lat_lon(k);
                (a.to_degrees(), b.to_degrees())
            })
            .unzip();
        Ok(Currents {
            fields,
            weight: sum,
            lat,
            lon,
        })
    }

    /// The weights of the cells inside `area`, or of all cells.
    fn weights(&self, area: Option<&LatLonBox>) -> Vec<f64> {
        (0..self.weight.len())
            .map(|i| {
                let inside = area.is_none_or(|b| b.contains(self.lat[i], self.lon[i]));
                if inside { self.weight[i] } else { 0.0 }
            })
            .collect()
    }
}

fn current_checks(c: &Cells) -> Vec<Check> {
    let currents = Currents::new(c);
    let f = || currents.as_ref().map_err(Clone::clone);
    let cells = || -> Result<f64, String> {
        let c = f()?;
        let [mu, mv, ou, ov] = &c.fields;
        let error: Vec<f64> = (0..c.weight.len())
            .map(|i| {
                if c.weight[i] > 0.0 {
                    (mu[i] - ou[i]).hypot(mv[i] - ov[i])
                } else {
                    0.0
                }
            })
            .collect();
        rms(&c.weight, &error).ok_or_else(no_cells)
    };
    let pattern = || -> Result<f64, String> {
        let c = f()?;
        let [mu, mv, ou, ov] = &c.fields;
        vector_correlation(&c.weights(None), (mu, mv), (ou, ov)).ok_or_else(no_cells)
    };
    let mut out = vec![
        Check::new(
            "current_cells",
            "RMS error of the yearly surface current of each sea cell",
            "m/s",
            LOWER,
            TIER2,
            cells(),
        ),
        Check::new(
            "current_pattern",
            "Pattern correlation of the yearly surface current",
            "",
            Goal::AtLeast(0.5),
            TIER2,
            pattern(),
        ),
    ];
    for (key, name, current, interior) in BASINS {
        let factor = || -> Result<f64, String> {
            let c = f()?;
            let [mu, mv, ou, ov] = &c.fields;
            let (wc, wi) = (c.weights(Some(&current)), c.weights(Some(&interior)));
            let ratio = |u: &Plane, v: &Plane| -> Result<f64, String> {
                let a = mean_speed(&wc, u, v).ok_or_else(no_cells)?;
                let b = mean_speed(&wi, u, v).ok_or_else(no_cells)?;
                Ok(a / b)
            };
            let r = ratio(mu, mv)? / ratio(ou, ov)?;
            Ok(r.max(1.0 / r))
        };
        out.push(Check::new(
            key,
            name,
            "×",
            Goal::AtMost(2.0),
            TIER2,
            factor(),
        ));
    }
    out
}

/// The global means of CERES EBAF Ed4.1 at the top of the atmosphere, in
/// W/m², for July 2005 to June 2015, with the clear sky of the total
/// region: the clear-sky outgoing infrared, the clear-sky reflected light,
/// and the longwave and the shortwave cloud effects. NASA (2021), Tables
/// 2-1 and 4-1.
pub const CERES: [f64; 4] = [265.9, 53.8, 25.8, -45.3];

/// The checks of the yearly global means of the radiation at the top of
/// the atmosphere against CERES. A run with no year in memory has no
/// values.
pub fn radiation_checks(radiation: Option<crate::Radiation>) -> Vec<Check> {
    let names = [
        (
            "clear_olr",
            "Error of the global mean clear-sky outgoing infrared",
        ),
        (
            "clear_reflected",
            "Error of the global mean clear-sky reflected light",
        ),
        (
            "longwave_cloud_effect",
            "Error of the global mean longwave cloud effect",
        ),
        (
            "shortwave_cloud_effect",
            "Error of the global mean shortwave cloud effect",
        ),
    ];
    let model = radiation.map(|r| {
        [
            r.clear_outgoing_w,
            r.clear_reflected_w(),
            r.longwave_effect_w(),
            r.shortwave_effect_w(),
        ]
    });
    names
        .iter()
        .enumerate()
        .map(|(k, &(key, name))| {
            let value = model
                .map(|m| m[k])
                .ok_or_else(|| "no year of the run in memory".to_owned());
            let mut check = Check::new(
                key,
                name,
                "W/m²",
                Goal::AtMost(5.0),
                TIER2,
                value.clone().map(|v| (v - CERES[k]).abs()),
            );
            if let Ok(v) = value {
                check.note = format!("model {v:.1} W/m², CERES {:.1} W/m²", CERES[k]);
            }
            check
        })
        .collect()
}

/// The check of the share of the volume of the sea ice in floes thicker
/// than 10 m at the end of the run, in %, from [`crate::RunState::thick_ice`].
pub fn thick_ice_check(share: f64) -> Check {
    Check::new(
        "thick_ice",
        "Share of the sea-ice volume in floes thicker than 10 m",
        "%",
        Goal::AtMost(10.0),
        TIER2,
        Ok(100.0 * share),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_across_the_antimeridian_holds_both_sides() {
        let b = bx(15.0, 40.0, 170.0, -140.0);
        assert!(b.contains(20.0, 175.0));
        assert!(b.contains(20.0, -150.0));
        assert!(!b.contains(20.0, 0.0));
        assert!(!b.contains(50.0, 175.0));
        assert!(REGIONS[0].2.contains(23.0, 10.0));
    }

    #[test]
    fn the_wet_half_needs_seventy_percent() {
        let mut p: [Plane; 12] = std::array::from_fn(|_| vec![1.0]);
        assert_eq!(wet_half(summer_share(&p, 0)), 0.0);
        for month in &mut p[3..9] {
            month[0] = 10.0;
        }
        assert_eq!(wet_half(summer_share(&p, 0)), 1.0);
        let dry: [Plane; 12] = std::array::from_fn(|_| vec![0.0]);
        assert!(wet_half(summer_share(&dry, 0)).is_nan());
    }
}
