//! The drift of the sea ice with the wind.
#![allow(clippy::needless_range_loop)]

use isotherm_sim::Grid;
use isotherm_sim::grid::Vector;
use isotherm_sim::ice_drift::{Drift, DriftParams};

const RADIUS: f64 = 6.371e6;
const DAY: f64 = 86_400.0;

fn params(max_fraction: f64) -> DriftParams {
    DriftParams {
        factor: 0.008,
        angle: 18f64.to_radians(),
        max_fraction,
        radius_m: RADIUS,
    }
}

fn lat(r: Vector) -> f64 {
    r[2].asin().to_degrees()
}

/// The wind of `speed` m/s toward the east at each cell.
fn east_wind(grid: &Grid, speed: f64) -> Vec<Vector> {
    (0..grid.len())
        .map(|i| {
            let r = grid.center(i);
            let e = [-r[1], r[0], 0.0];
            let l = (e[0] * e[0] + e[1] * e[1]).sqrt().max(1e-12);
            e.map(|x| speed * x / l)
        })
        .collect()
}

struct Ice {
    h: Vec<f64>,
    a: Vec<f64>,
    snow: Vec<f64>,
    ts: Vec<f64>,
}

/// Ice between the latitudes `lo` and `hi`.
fn band(grid: &Grid, lo: f64, hi: f64, a: f64) -> Ice {
    let n = grid.len();
    let mut ice = Ice {
        h: vec![0.0; n],
        a: vec![0.0; n],
        snow: vec![0.0; 2 * n],
        ts: vec![271.35; n],
    };
    for i in 0..n {
        let l = lat(grid.center(i));
        if (lo..hi).contains(&l) {
            ice.a[i] = a;
            ice.h[i] = a * (1.0 + 0.01 * (i % 7) as f64);
            ice.snow[2 * i] = 50.0 + (i % 5) as f64;
            ice.ts[i] = 250.0 + (i % 3) as f64;
        }
    }
    ice
}

fn totals(grid: &Grid, ice: &Ice) -> [f64; 4] {
    let mut t = [0.0; 4];
    for i in 0..grid.len() {
        let w = grid.area(i);
        t[0] += w * ice.h[i];
        t[1] += w * ice.a[i];
        t[2] += w * ice.a[i] * ice.snow[2 * i];
        t[3] += w * ice.a[i] * ice.h[i].signum() * lat(grid.center(i));
    }
    t
}

fn step(grid: &Grid, land: &[bool], wind: &[Vector], p: &DriftParams, ice: &mut Ice, days: usize) {
    let mut drift = Drift::default();
    for _ in 0..days {
        drift.step(
            grid,
            land,
            wind,
            p,
            DAY,
            &mut ice.h,
            &mut ice.a,
            &mut ice.snow,
            2,
            &mut ice.ts,
        );
    }
}

#[test]
fn the_drift_keeps_the_ice_and_the_snow_and_turns_to_the_right_in_the_north() {
    let grid = Grid::new(32);
    let land = vec![false; grid.len()];
    let wind = east_wind(&grid, 10.0);
    let p = params(1.0);
    for (lo, hi, sign) in [(60.0, 75.0, -1.0), (-75.0, -60.0, 1.0)] {
        let mut ice = band(&grid, lo, hi, 0.5);
        let before = totals(&grid, &ice);
        step(&grid, &land, &wind, &p, &mut ice, 30);
        let after = totals(&grid, &ice);
        for k in 0..3 {
            assert!(
                (after[k] - before[k]).abs() <= 1e-12 * before[k],
                "total {k}: {} against {}",
                after[k],
                before[k]
            );
        }
        // An east wind moves the ice south in the north (to the right) and
        // north in the south (to the left).
        let mean = |t: [f64; 4]| t[3] / t[1];
        let moved = mean(after) - mean(before);
        assert!(sign * moved > 0.1, "the mean latitude moved by {moved}°");
        for i in 0..grid.len() {
            assert!(ice.a[i] <= 1.0 + 1e-12 && ice.a[i] >= 0.0);
            assert!(ice.ts[i] >= 250.0 - 1e-9 && ice.ts[i] <= 271.35 + 1e-9);
        }
    }
}

#[test]
fn compact_ice_does_not_converge_and_ice_does_not_cross_a_coast() {
    let grid = Grid::new(32);
    let n = grid.len();
    // Land north of 80°N, ice between 60°N and 80°N at the largest share,
    // and a wind toward the north that would push the ice into the land.
    let land: Vec<bool> = (0..n).map(|i| lat(grid.center(i)) >= 80.0).collect();
    let wind: Vec<Vector> = (0..n)
        .map(|i| {
            let r = grid.center(i);
            let north = [-r[0] * r[2], -r[1] * r[2], 1.0 - r[2] * r[2]];
            let l = (north[0] * north[0] + north[1] * north[1] + north[2] * north[2])
                .sqrt()
                .max(1e-12);
            north.map(|x| 10.0 * x / l)
        })
        .collect();
    let p = DriftParams {
        angle: 0.0,
        ..params(0.89)
    };
    let mut ice = band(&grid, 60.0, 80.0, 0.89);
    let before = totals(&grid, &ice);
    let h0 = ice.h.clone();
    step(&grid, &land, &wind, &p, &mut ice, 30);
    let after = totals(&grid, &ice);
    assert!((after[0] - before[0]).abs() <= 1e-12 * before[0]);
    for i in 0..n {
        assert!(
            ice.a[i] <= 0.89 + 1e-12,
            "cell {i} has the share {}",
            ice.a[i]
        );
        if land[i] {
            assert_eq!(ice.h[i], 0.0);
        }
    }
    // The pack is compact and the coast blocks it, so no cell changes.
    for i in 0..n {
        assert!(
            (ice.h[i] - h0[i]).abs() <= 1e-9,
            "cell {i}: {} against {}",
            ice.h[i],
            h0[i]
        );
    }
}

fn lon(r: Vector) -> f64 {
    r[1].atan2(r[0]).to_degrees()
}

/// The wind of `speed` m/s toward the north-east at each cell.
fn north_east_wind(grid: &Grid, speed: f64) -> Vec<Vector> {
    (0..grid.len())
        .map(|i| {
            let r = grid.center(i);
            let e = [-r[1], r[0], 0.0];
            let le = (e[0] * e[0] + e[1] * e[1]).sqrt().max(1e-12);
            let north = [-r[0] * r[2], -r[1] * r[2], 1.0 - r[2] * r[2]];
            let ln = (north[0] * north[0] + north[1] * north[1] + north[2] * north[2])
                .sqrt()
                .max(1e-12);
            std::array::from_fn(|k| speed * (e[k] / le + north[k] / ln) / 2f64.sqrt())
        })
        .collect()
}

#[test]
fn a_compact_pack_in_a_corner_of_the_coast_does_not_pile_up() {
    let grid = Grid::new(32);
    let n = grid.len();
    // Land north of 75°N and east of 60°E, and a wind that pushes the pack
    // into the corner for a year.
    let land: Vec<bool> = (0..n)
        .map(|i| {
            let r = grid.center(i);
            lat(r) >= 75.0 || (lat(r) >= 40.0 && lon(r) >= 60.0 && lon(r) <= 150.0)
        })
        .collect();
    let wind = north_east_wind(&grid, 10.0);
    let p = params(0.89);
    let mut ice = band(&grid, 50.0, 75.0, 0.89);
    for i in 0..n {
        if land[i] {
            ice.h[i] = 0.0;
            ice.a[i] = 0.0;
        }
    }
    let before = totals(&grid, &ice);
    let start = ice.h.iter().cloned().fold(0.0, f64::max);
    step(&grid, &land, &wind, &p, &mut ice, 365);
    let after = totals(&grid, &ice);
    assert!((after[0] - before[0]).abs() <= 1e-9 * before[0]);
    let largest = ice.h.iter().cloned().fold(0.0, f64::max);
    assert!(
        largest <= 1.01 * start,
        "the thickest cell has {largest} m against {start} m at the start"
    );
}

#[test]
fn a_wide_compact_pack_in_open_sea_drifts() {
    // A face of 64 cells puts about 20 cells across the band.
    let grid = Grid::new(64);
    let land = vec![false; grid.len()];
    let wind = east_wind(&grid, 10.0);
    // A compact band and a loose band of the same place move by about the
    // same distance.
    let mut moved = [0.0; 2];
    for (k, a) in [0.89, 0.3].into_iter().enumerate() {
        let mut ice = band(&grid, 55.0, 85.0, a);
        let before = totals(&grid, &ice);
        step(&grid, &land, &wind, &params(0.89), &mut ice, 30);
        let after = totals(&grid, &ice);
        moved[k] = after[3] / after[1] - before[3] / before[1];
    }
    assert!(
        moved[0] < -0.1 && moved[0] <= 0.95 * moved[1],
        "the compact band moved {}° and the loose band {}°",
        moved[0],
        moved[1]
    );
}

/// Ice that drifts into water above the freezing point melts at once when
/// the heat of the water is enough, so the front of a pack leaves no film of
/// ice on warm water, and the heat of the water and the ice is kept.
#[test]
fn ice_that_drifts_into_warm_water_melts_at_once() {
    use isotherm_sim::ice_drift::melt_at_once;
    const FREEZING: f64 = 271.35;
    const CAPACITY: f64 = 4.0e6 * 50.0;
    const ICE_LATENT: f64 = 917.0 * 3.34e5;
    const FUSION: f64 = 3.34e5;
    let grid = Grid::new(32);
    let land = vec![false; grid.len()];
    let wind = east_wind(&grid, 10.0);
    let mut ice = band(&grid, 60.0, 80.0, 0.89);
    let mut t: Vec<f64> = (0..grid.len())
        .map(|i| {
            if lat(grid.center(i)) < 60.0 {
                FREEZING + 0.5
            } else {
                FREEZING
            }
        })
        .collect();
    let energy = |ice: &Ice, t: &[f64]| -> f64 {
        (0..grid.len())
            .map(|i| {
                let snow = ice.a[i] * ice.snow[2 * i];
                grid.area(i) * (CAPACITY * t[i] - ice.h[i] * ICE_LATENT - snow * FUSION)
            })
            .sum()
    };
    let before = energy(&ice, &t);
    let mut melted = 0;
    for _ in 0..60 {
        step(&grid, &land, &wind, &params(0.89), &mut ice, 1);
        for i in 0..grid.len() {
            if ice.h[i] <= 0.0 {
                continue;
            }
            let snow = ice.a[i] * ice.snow[2 * i];
            if let Some(t1) =
                melt_at_once(t[i], ice.h[i], snow, FREEZING, CAPACITY, ICE_LATENT, FUSION)
            {
                assert!(t1 >= FREEZING);
                t[i] = t1;
                ice.h[i] = 0.0;
                ice.a[i] = 0.0;
                ice.snow[2 * i] = 0.0;
                melted += 1;
            }
        }
    }
    let after = energy(&ice, &t);
    assert!(melted > 0);
    assert!(
        (after - before).abs() <= 1e-12 * before.abs(),
        "{before} {after}"
    );
    let films = (0..grid.len())
        .filter(|&i| ice.h[i] > 0.0 && ice.h[i] < 1e-6 && t[i] > FREEZING)
        .count();
    assert_eq!(films, 0);
}
