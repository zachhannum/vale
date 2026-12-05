//! The regional checks: the rain of a few regions of land against the
//! climatology of Beck et al. (2023), the sea surface temperature of the
//! North Atlantic against ERA5, and the subtropical high and the edge of the
//! trade winds of each hemisphere in January and July.

use std::f64::consts::TAU;

use isotherm_fields::Output;

use super::{Cells, LatLonBox, Plane, TIER2, bx, no_cells};
use crate::observations::stats::{mean, peak_latitude, sign_change_latitude};
use crate::observations::{Check, Goal};

/// The Deccan plateau.
const DECCAN: LatLonBox = bx(8.0, 24.0, 72.0, 84.0);

/// The US Great Plains, and its western and eastern halves.
const PLAINS: LatLonBox = bx(30.0, 49.0, -105.0, -95.0);
const PLAINS_WEST: LatLonBox = bx(30.0, 49.0, -105.0, -100.0);
const PLAINS_EAST: LatLonBox = bx(30.0, 49.0, -100.0, -95.0);

/// The land east of the Andes from 35 to 50° S.
const PATAGONIA: LatLonBox = bx(-50.0, -35.0, -70.0, -62.0);

/// Western Argentina, north of Patagonia and east of the Andes.
const WESTERN_ARGENTINA: LatLonBox = bx(-35.0, -22.0, -70.0, -62.0);

/// Northeast Brazil.
const NORTHEAST_BRAZIL: LatLonBox = bx(-15.0, -2.0, -45.0, -35.0);

/// The North Atlantic from 40 to 65° N.
const NORTH_ATLANTIC: LatLonBox = bx(40.0, 65.0, -60.0, -5.0);

/// June to September.
const JJAS: [usize; 4] = [5, 6, 7, 8];

/// The largest relative error of the rain of a region that passes, in
/// percent.
const RAIN_TARGET: f64 = 30.0;

/// The checks of the regions.
pub(super) fn regional_checks(c: &Cells) -> Vec<Check> {
    let mut out = rain_checks(c);
    out.push(Check::new(
        "region_north_atlantic_sst",
        "Error of the yearly sea surface temperature of the North Atlantic, 40 to 65° N",
        "K",
        Goal::AtMost(2.0),
        TIER2,
        north_atlantic(c),
    ));
    out.extend(circulation_month_checks(c));
    out
}

/// The area-weighted monthly means of the model and the observations of the
/// land cells of a box.
fn box_months(
    c: &Cells,
    area: &LatLonBox,
    model: &[Plane; 12],
    obs: &[Plane; 12],
) -> Result<([f64; 12], [f64; 12]), String> {
    let inside: Vec<bool> = (0..c.area.len())
        .map(|i| c.land[i] && area.contains(c.lat[i], c.lon[i]))
        .collect();
    let mut m = [0.0; 12];
    let mut o = [0.0; 12];
    for k in 0..12 {
        // The model counts only the cells that have an observation.
        let w: Vec<f64> = (0..c.area.len())
            .map(|i| {
                if inside[i] && obs[k][i].is_finite() {
                    c.area[i]
                } else {
                    0.0
                }
            })
            .collect();
        m[k] = mean(&w, &model[k]).ok_or_else(no_cells)?;
        o[k] = mean(&w, &obs[k]).ok_or_else(no_cells)?;
    }
    Ok((m, o))
}

fn sum(m: &[f64; 12], months: &[usize]) -> f64 {
    months.iter().map(|&k| m[k]).sum()
}

/// The relative error of `model` against `obs`, in percent, and a note with
/// both values.
fn relative(model: f64, obs: f64, unit: &str) -> Result<(f64, String), String> {
    if obs.abs() < 1e-9 {
        return Err("the observed value is zero".to_owned());
    }
    let error = 100.0 * (model - obs) / obs;
    Ok((
        error.abs(),
        format!("{model:.2} against {obs:.2} {unit} ({error:+.0} %)"),
    ))
}

/// A check whose value comes with a note.
fn noted(
    key: &'static str,
    name: &'static str,
    unit: &'static str,
    goal: Goal,
    value: Result<(f64, String), String>,
) -> Check {
    let (value, note) = match value {
        Ok((v, n)) => (Ok(v), n),
        Err(e) => (Err(e), String::new()),
    };
    let mut check = Check::new(key, name, unit, goal, TIER2, value);
    if check.value.is_some() {
        check.note = note;
    }
    check
}

/// 1 if `model` has the sign of `obs`, else 0. A difference of 0 has no
/// sign.
fn same_sign(model: f64, obs: f64) -> f64 {
    if model * obs > 0.0 { 1.0 } else { 0.0 }
}

/// The month of the first harmonic of twelve monthly values, from 0 at the
/// middle of January.
fn phase_month(m: &[f64; 12]) -> f64 {
    let (mut s, mut c) = (0.0, 0.0);
    for (k, v) in m.iter().enumerate() {
        let a = TAU * k as f64 / 12.0;
        s += v * a.sin();
        c += v * a.cos();
    }
    (s.atan2(c) / TAU * 12.0).rem_euclid(12.0)
}

/// The shortest distance between two months on the circle of the year.
fn month_distance(a: f64, b: f64) -> f64 {
    ((a - b + 6.0).rem_euclid(12.0) - 6.0).abs()
}

fn rain_checks(c: &Cells) -> Vec<Check> {
    let model = c.model(Output::Precipitation);
    let obs = c.obs("precipitation");
    let months = |area: &LatLonBox| -> Result<([f64; 12], [f64; 12]), String> {
        let m = model.as_ref().map_err(Clone::clone)?;
        let o = obs.as_ref().map_err(Clone::clone)?;
        box_months(c, area, m, o)
    };
    let all: Vec<usize> = (0..12).collect();
    let year = |area: &LatLonBox| -> Result<(f64, String), String> {
        let (m, o) = months(area)?;
        relative(sum(&m, &all) / 12.0, sum(&o, &all) / 12.0, "mm/day")
    };
    let mut out = Vec::new();
    out.push(noted(
        "region_deccan_jjas_rain",
        "Error of the rain of the Deccan, June to September",
        "%",
        Goal::AtMost(RAIN_TARGET),
        months(&DECCAN)
            .and_then(|(m, o)| relative(sum(&m, &JJAS) / 4.0, sum(&o, &JJAS) / 4.0, "mm/day")),
    ));
    out.push(noted(
        "region_deccan_jjas_share",
        "Error of the share of the yearly rain of the Deccan in June to September",
        "%",
        Goal::AtMost(10.0),
        months(&DECCAN).map(|(m, o)| {
            let (sm, so) = (
                100.0 * sum(&m, &JJAS) / sum(&m, &all),
                100.0 * sum(&o, &JJAS) / sum(&o, &all),
            );
            ((sm - so).abs(), format!("{sm:.0} % against {so:.0} %"))
        }),
    ));
    out.push(noted(
        "region_plains_rain",
        "Error of the yearly rain of the US Great Plains",
        "%",
        Goal::AtMost(RAIN_TARGET),
        year(&PLAINS),
    ));
    out.push(noted(
        "region_plains_gradient_sign",
        "Sign of the difference of the yearly rain of the east and the west of the US Great Plains, 1 if it is the observed sign",
        "",
        Goal::AtLeast(1.0),
        months(&PLAINS_EAST).and_then(|(me, oe)| {
            let (mw, ow) = months(&PLAINS_WEST)?;
            let dm = (sum(&me, &all) - sum(&mw, &all)) / 12.0;
            let d_obs = (sum(&oe, &all) - sum(&ow, &all)) / 12.0;
            Ok((
                same_sign(dm, d_obs),
                format!("{dm:.2} against {d_obs:.2} mm/day, east minus west"),
            ))
        }),
    ));
    out.push(noted(
        "region_patagonia_rain",
        "Error of the yearly rain east of the Andes, 35 to 50° S",
        "%",
        Goal::AtMost(RAIN_TARGET),
        year(&PATAGONIA),
    ));
    out.push(noted(
        "region_western_argentina_rain",
        "Error of the yearly rain of western Argentina",
        "%",
        Goal::AtMost(RAIN_TARGET),
        year(&WESTERN_ARGENTINA),
    ));
    out.push(noted(
        "region_ne_brazil_rain",
        "Error of the yearly rain of northeast Brazil",
        "%",
        Goal::AtMost(RAIN_TARGET),
        year(&NORTHEAST_BRAZIL),
    ));
    out.push(noted(
        "region_ne_brazil_peak",
        "Error of the month of the peak of the rain of northeast Brazil",
        "months",
        Goal::AtMost(1.0),
        months(&NORTHEAST_BRAZIL).map(|(m, o)| {
            let (pm, po) = (phase_month(&m), phase_month(&o));
            (
                month_distance(pm, po),
                format!("month {:.1} against {:.1}", pm + 1.0, po + 1.0),
            )
        }),
    ));
    out
}

fn north_atlantic(c: &Cells) -> Result<f64, String> {
    let m = c.model_year(Output::SeaSurfaceTemperature)?;
    let o = c.obs_year("sea_surface_temperature")?;
    let w: Vec<f64> = (0..c.area.len())
        .map(|i| {
            if c.sea[i] && NORTH_ATLANTIC.contains(c.lat[i], c.lon[i]) && o[i].is_finite() {
                c.area[i]
            } else {
                0.0
            }
        })
        .collect();
    let e: Vec<f64> = m.iter().zip(&o).map(|(a, b)| a - b).collect();
    mean(&w, &e).map(f64::abs).ok_or_else(no_cells)
}

/// The monthly planes of a field, or why it has none.
type Months = Result<[Plane; 12], String>;

/// The latitude of the subtropical high and of the edge of the trade winds
/// of each hemisphere, in January and July.
fn circulation_month_checks(c: &Cells) -> Vec<Check> {
    let band = c.fine_band();
    let pressure = (c.model(Output::Pressure), c.obs("pressure"));
    let wind = (c.model(Output::WindEast), c.obs("wind_east"));
    let error = |planes: &(Months, Months),
                 month: usize,
                 find: &dyn Fn(&[crate::observations::stats::Band]) -> Option<f64>|
     -> Result<f64, String> {
        let m = &planes.0.as_ref().map_err(Clone::clone)?[month];
        let o = &planes.1.as_ref().map_err(Clone::clone)?[month];
        let w: Vec<f64> = (0..c.area.len())
            .map(|i| if o[i].is_finite() { c.area[i] } else { 0.0 })
            .collect();
        let at = |p: &Plane| find(&c.zonal(&w, p, band)).ok_or_else(no_cells);
        Ok((at(m)? - at(o)?).abs())
    };
    const CASES: [(&str, &str, &str, &str, usize, bool); 4] = [
        (
            "pressure_high_north_jan",
            "Error of the latitude of the subtropical high, north, January",
            "wind_sign_north_jan",
            "Error of the latitude of the edge of the trade winds, north, January",
            0,
            true,
        ),
        (
            "pressure_high_north_jul",
            "Error of the latitude of the subtropical high, north, July",
            "wind_sign_north_jul",
            "Error of the latitude of the edge of the trade winds, north, July",
            6,
            true,
        ),
        (
            "pressure_high_south_jan",
            "Error of the latitude of the subtropical high, south, January",
            "wind_sign_south_jan",
            "Error of the latitude of the edge of the trade winds, south, January",
            0,
            false,
        ),
        (
            "pressure_high_south_jul",
            "Error of the latitude of the subtropical high, south, July",
            "wind_sign_south_jul",
            "Error of the latitude of the edge of the trade winds, south, July",
            6,
            false,
        ),
    ];
    let mut out = Vec::new();
    for (high_key, high_name, edge_key, edge_name, month, north) in CASES {
        let (lo, hi) = if north { (15.0, 45.0) } else { (-45.0, -15.0) };
        let (from, to) = if north { (15.0, 50.0) } else { (-15.0, -50.0) };
        out.push(Check::new(
            high_key,
            high_name,
            "°",
            Goal::AtMost(5.0),
            TIER2,
            error(&pressure, month, &|b| peak_latitude(b, lo, hi)),
        ));
        out.push(Check::new(
            edge_key,
            edge_name,
            "°",
            Goal::AtMost(5.0),
            TIER2,
            error(&wind, month, &|b| sign_change_latitude(b, from, to)),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_distance_wraps_the_year() {
        assert!((month_distance(11.5, 0.5) - 1.0).abs() < 1e-12);
        assert!((month_distance(2.0, 5.0) - 3.0).abs() < 1e-12);
    }

    #[test]
    fn phase_month_finds_a_peak() {
        let mut m = [0.0; 12];
        m[3] = 1.0;
        assert!((phase_month(&m) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn relative_error_is_absolute_with_a_signed_note() {
        let (v, note) = relative(0.5, 1.0, "mm/day").unwrap();
        assert!((v - 50.0).abs() < 1e-12);
        assert!(note.contains("-50 %"));
        assert!(relative(1.0, 0.0, "mm/day").is_err());
    }

    #[test]
    fn the_gradient_check_tests_only_the_sign() {
        assert_eq!(same_sign(0.5, 1.0), 1.0);
        assert_eq!(same_sign(3.0, 1.0), 1.0);
        assert_eq!(same_sign(-0.1, 1.0), 0.0);
        assert_eq!(same_sign(0.0, 1.0), 0.0);
        assert_eq!(same_sign(-2.0, -1.0), 1.0);
    }
}
