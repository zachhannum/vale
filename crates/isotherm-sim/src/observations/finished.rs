//! The checks of the land points of 1°: the yearly temperature and the
//! yearly precipitation at the resolution of the finishing grid, and the
//! rain shadow of the southern Andes.

use isotherm_fields::{Field, Output, Period};
use vale_terrain::math::lonlat_to_dir;

use super::checks::{LatLonBox, bx};
use super::reference::PointReference;
use super::{Check, Goal, RunMeans};
use crate::Fine;

/// The phase of the checks of the precipitation.
const TIER2: u8 = 3;

/// The values of the finishing step of a run.
#[derive(Clone, Copy)]
pub struct Finished<'a> {
    /// The tables of the values at the resolution of the terrain for the
    /// finishing grid.
    pub fine: &'a Fine,
    pub temperature: &'a Field,
    pub precipitation: &'a Field,
}

/// The land west and east of the southern Andes.
const ANDES_WEST: LatLonBox = bx(-50.0, -40.0, -76.0, -72.5);
const ANDES_EAST: LatLonBox = bx(-50.0, -40.0, -71.0, -66.0);

/// The finished yearly values of an output, at the resolution of the
/// terrain.
fn year_of<'a>(run: &'a RunMeans, output: Output) -> Option<(&'a Fine, &'a [f32])> {
    let f = run.finished.as_ref()?;
    let field = match output {
        Output::Temperature => f.temperature,
        _ => f.precipitation,
    };
    Some((f.fine, field.get(Period::Year)?))
}

/// The goal of the rain shadow of the southern Andes. The spline of the
/// rain of the grid of 32 gives about 0.27, and the observed ratio is
/// about 0.09, so only a run with the orographic rain meets it.
const SHADOW_GOAL: f64 = 0.15;

/// The yearly precipitation of the run at a point, in mm/day.
fn rain_at(fine: &Fine, year: &[f32], p: &PointReference) -> f64 {
    f64::from(
        fine.value_at(year, lonlat_to_dir(p.lon, p.lat), true)
            .max(0.0),
    )
}

/// The checks of the land points. A run with no finished values has none,
/// so the last values of these checks come from the finishing step only.
pub fn point_checks(run: &RunMeans, points: &[PointReference]) -> Vec<Check> {
    let mut out = Vec::new();
    if let Some((fine, year)) = year_of(run, Output::Temperature) {
        out.push(Check::new(
            "land_points",
            "RMS error of the yearly mean of each land point of 1°",
            "K",
            Goal::AtMost(3.5),
            2,
            Ok(point_rms(points, |p| {
                let d = lonlat_to_dir(p.lon, p.lat);
                let t = fine.temperature_at_height(year, d, p.height_m as f32, true);
                Some((f64::from(t), p.year_c))
            })),
        ));
    }
    let has_rain = points.iter().any(|p| p.precipitation.is_some());
    if let (Some((fine, year)), true) = (year_of(run, Output::Precipitation), has_rain) {
        out.push(Check::new(
            "precip_land_points",
            "RMS error of the yearly precipitation of each land point of 1°",
            "mm/day",
            Goal::NoWorse {
                higher_better: false,
            },
            TIER2,
            Ok(point_rms(points, |p| {
                Some((rain_at(fine, year, p), p.precipitation?))
            })),
        ));
        let model = shadow(points, |p| Some(rain_at(fine, year, p)));
        let observed = shadow(points, |p| p.precipitation);
        let mut check = Check::new(
            "andes_shadow",
            "Ratio of the yearly precipitation east and west of the southern Andes",
            "",
            Goal::AtMost(SHADOW_GOAL),
            TIER2,
            model.ok_or_else(|| "no points west of the Andes".to_owned()),
        );
        if let Some(o) = observed {
            check.note = format!("observed {o:.3}");
        }
        out.push(check);
    }
    out
}

/// The RMS of the difference of the pairs `(model, observed)` of each
/// point, weighted by the area of the point.
fn point_rms(
    points: &[PointReference],
    pair: impl Fn(&PointReference) -> Option<(f64, f64)>,
) -> f64 {
    let (sum, weight) = points.iter().fold((0.0, 0.0), |(s, w), p| match pair(p) {
        Some((model, observed)) => {
            let area = p.lat.to_radians().cos();
            let e = model - observed;
            (s + e * e * area, w + area)
        }
        None => (s, w),
    });
    (sum / weight.max(f64::MIN_POSITIVE)).sqrt()
}

/// The mean of `rain` over the points east of the southern Andes, over
/// its mean west of them, weighted by area.
fn shadow(points: &[PointReference], rain: impl Fn(&PointReference) -> Option<f64>) -> Option<f64> {
    let mean = |b: &LatLonBox| {
        let (sum, weight) = (points.iter())
            .filter(|p| b.contains(p.lat, p.lon))
            .filter_map(|p| Some((rain(p)?, p.lat.to_radians().cos())))
            .fold((0.0, 0.0), |(s, w), (r, a)| (s + r * a, w + a));
        (weight > 0.0).then(|| sum / weight)
    };
    let west = mean(&ANDES_WEST)?;
    (west > 0.0).then(|| mean(&ANDES_EAST).map(|east| east / west))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(lat: f64, lon: f64, p: f64) -> PointReference {
        PointReference {
            lat,
            lon,
            height_m: 0.0,
            year_c: 0.0,
            precipitation: Some(p),
        }
    }

    #[test]
    fn the_shadow_is_the_ratio_of_east_to_west() {
        let points = [point(-45.0, -74.0, 6.0), point(-45.0, -68.0, 1.5)];
        let ratio = shadow(&points, |p| p.precipitation).unwrap();
        assert!((ratio - 0.25).abs() < 1e-12);
        assert!(shadow(&points[..1], |p| p.precipitation).is_none());
    }

    #[test]
    fn the_rms_skips_points_with_no_value() {
        let points = [point(0.0, 0.0, 2.0), point(0.0, 1.0, 4.0)];
        let rms = point_rms(&points, |p| {
            (p.lon == 0.0).then_some((3.0, p.precipitation?))
        });
        assert!((rms - 1.0).abs() < 1e-12);
    }
}
