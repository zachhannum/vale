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
    // The pack is compact, so its northern cells keep their ice, and the
    // ice at the southern edge leaves.
    let edge: Vec<usize> = (0..n)
        .filter(|&i| (60.0..62.0).contains(&lat(grid.center(i))))
        .collect();
    let top: Vec<usize> = (0..n)
        .filter(|&i| (78.0..80.0).contains(&lat(grid.center(i))))
        .collect();
    assert!(edge.iter().all(|&i| ice.h[i] < h0[i]));
    for &i in &top {
        assert!(
            (ice.h[i] - h0[i]).abs() <= 1e-9,
            "cell {i}: {} against {}",
            ice.h[i],
            h0[i]
        );
    }
}
