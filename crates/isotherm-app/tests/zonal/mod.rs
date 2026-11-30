//! A zonal temperature field and ice cover for the tests of the result.

// Each test file uses a part of the helpers.
#![allow(dead_code)]

use isotherm_fields::{Means, Output};
use vale_terrain::{face_dir, unwarp};

pub const FACE: usize = 16;

/// The temperature of a zonal field at a latitude, warmer by one degree
/// for each month.
pub fn zonal(lat: f64, month: usize) -> f64 {
    30.0 - 60.0 * lat.sin().powi(2) + month as f64
}

/// The latitude of each cell, in radians.
fn lats() -> Vec<f64> {
    let n = FACE;
    (0..6 * n * n)
        .map(|i| {
            let (face, y, x) = (i / (n * n), i / n % n, i % n);
            let s = |k: usize| unwarp((k as f64 + 0.5) / n as f64 * 2.0 - 1.0);
            face_dir(face, s(x), s(y))[2].asin()
        })
        .collect()
}

/// The ice cover of the zonal field at a latitude: none at the equator,
/// full at the poles.
pub fn zonal_ice(lat: f64) -> f64 {
    lat.sin().powi(2)
}

/// Means of twelve months of the zonal field.
pub fn zonal_means() -> Means {
    let lats = lats();
    let mut means = Means::new(FACE, &[Output::Temperature]);
    for month in 0..12 {
        let values: Vec<f64> = lats.iter().map(|&lat| zonal(lat, month)).collect();
        means.add(month, &[&values]);
    }
    means.close();
    means
}

/// Means of twelve months of the zonal field and its ice cover.
pub fn zonal_means_with_ice() -> Means {
    let lats = lats();
    let ice: Vec<f64> = lats.iter().map(|&lat| zonal_ice(lat)).collect();
    let mut means = Means::new(FACE, &[Output::Temperature, Output::IceCover]);
    for month in 0..12 {
        let values: Vec<f64> = lats.iter().map(|&lat| zonal(lat, month)).collect();
        means.add(month, &[&values, &ice]);
    }
    means.close();
    means
}

/// Means of twelve months of the zonal field with all the outputs of
/// tier 2: a pressure of 1,013 hPa, a wind of 6 m/s to the east and 2 m/s
/// to the north, a current of 0.2 m/s to the east and 0.1 m/s to the
/// south, and a sea surface 2 °C warmer than the air. The water cycle has
/// a humidity of 8 g/kg, a cloud cover of 0.6, 3 mm/day of precipitation
/// with 0.5 mm/day of snow, 80 mm of soil water, a vegetation cover of
/// 0.5, and 1 mm/day of runoff. All outputs have values on land and sea.
pub fn zonal_means_with_flows() -> Means {
    let lats = lats();
    let ice: Vec<f64> = lats.iter().map(|&lat| zonal_ice(lat)).collect();
    let fill = |v: f64| vec![v; lats.len()];
    let (pressure, wind_e, wind_n) = (fill(1013.0), fill(6.0), fill(2.0));
    let (current_e, current_n) = (fill(0.2), fill(-0.1));
    let (humidity, cloud, precipitation, snow) = (fill(8.0), fill(0.6), fill(3.0), fill(0.5));
    let (soil, vegetation, runoff) = (fill(80.0), fill(0.5), fill(1.0));
    let mut means = Means::new(FACE, &Output::ALL);
    for month in 0..12 {
        let values: Vec<f64> = lats.iter().map(|&lat| zonal(lat, month)).collect();
        let sst: Vec<f64> = values.iter().map(|t| t + 2.0).collect();
        means.add(
            month,
            &[
                &values,
                &ice,
                &pressure,
                &wind_e,
                &wind_n,
                &current_e,
                &current_n,
                &sst,
                &humidity,
                &cloud,
                &precipitation,
                &snow,
                &soil,
                &vegetation,
                &runoff,
            ],
        );
    }
    means.close();
    means
}
