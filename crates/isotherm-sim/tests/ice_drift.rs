//! The drift of the sea ice with the wind.
#![allow(clippy::needless_range_loop)]

use isotherm_sim::Grid;
use isotherm_sim::grid::Vector;
use isotherm_sim::ice_drift::{Drift, DriftParams};

const RADIUS: f64 = 6.371e6;
const DAY: f64 = 86_400.0;

fn params(max_fraction: f64) -> DriftParams {
    DriftParams {
        factor: 0.02,
        angle: 25f64.to_radians(),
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
/// ice on warm water. The settling keeps the heat of the air, the water,
/// and the ice.
#[test]
fn ice_that_drifts_into_warm_water_melts_at_once() {
    use isotherm_sim::ice_drift::{Heat, settle};
    let h = Heat {
        freezing_k: 271.35,
        air_capacity: 1.0e7,
        ocean_capacity: 4.0e6 * 50.0,
        ice_latent: 917.0 * 3.34e5,
        fusion: 3.34e5,
    };
    let grid = Grid::new(32);
    let land = vec![false; grid.len()];
    let wind = east_wind(&grid, 10.0);
    let mut ice = band(&grid, 60.0, 80.0, 0.89);
    let mut t: Vec<f64> = (0..grid.len())
        .map(|i| {
            if (60.0..80.0).contains(&lat(grid.center(i))) {
                250.0
            } else {
                h.freezing_k + 0.5
            }
        })
        .collect();
    // The water under ice is at the freezing point.
    let energy = |ice: &Ice, t: &[f64]| -> f64 {
        (0..grid.len())
            .map(|i| {
                let snow = ice.a[i] * ice.snow[2 * i];
                let water = if ice.h[i] > 0.0 { h.freezing_k } else { t[i] };
                grid.area(i)
                    * (h.air_capacity * t[i] + h.ocean_capacity * water
                        - ice.h[i] * h.ice_latent
                        - snow * h.fusion)
            })
            .sum()
    };
    let before = energy(&ice, &t);
    let mut melted = 0;
    for _ in 0..60 {
        let frozen: Vec<bool> = ice.h.iter().map(|&x| x > 0.0).collect();
        step(&grid, &land, &wind, &params(0.89), &mut ice, 1);
        for i in 0..grid.len() {
            let cell = [ice.h[i], ice.a[i], ice.snow[2 * i], t[i]];
            let next = settle(frozen[i], cell, &h);
            if !frozen[i] && cell[0] > 0.0 && next[0] == 0.0 {
                assert!(next[3] >= h.freezing_k);
                melted += 1;
            }
            [ice.h[i], ice.a[i], ice.snow[2 * i], t[i]] = next;
        }
    }
    let after = energy(&ice, &t);
    assert!(melted > 0);
    assert!(
        (after - before).abs() <= 1e-12 * before.abs(),
        "{before} {after}"
    );
    let films = (0..grid.len())
        .filter(|&i| ice.h[i] > 0.0 && ice.h[i] < 1e-6 && t[i] > h.freezing_k)
        .count();
    assert_eq!(films, 0);
}

/// A cell that the ice leaves mixes its air with the water under the ice,
/// and ice that the warm water cannot melt cools the water to the freezing
/// point. Both keep the heat.
#[test]
fn settling_keeps_the_heat_of_a_cell() {
    use isotherm_sim::ice_drift::{Heat, settle};
    let h = Heat {
        freezing_k: 271.35,
        air_capacity: 1.0e7,
        ocean_capacity: 2.0e8,
        ice_latent: 917.0 * 3.34e5,
        fusion: 3.34e5,
    };
    let energy = |frozen: bool, [ice, a, snow, t]: [f64; 4]| {
        let water = if frozen { h.freezing_k } else { t };
        h.air_capacity * t + h.ocean_capacity * water - ice * h.ice_latent - a * snow * h.fusion
    };
    // The ice left a cell with cold air.
    let left = settle(true, [0.0, 0.0, 0.0, 250.0], &h);
    assert_eq!(&left[..3], &[0.0; 3]);
    assert!(left[3] < h.freezing_k && left[3] > 250.0);
    let before = h.air_capacity * 250.0 + h.ocean_capacity * h.freezing_k;
    assert!((energy(false, left) - before).abs() <= 1e-12 * before);
    // Thick ice drifted into water that is a little warm.
    let cell = [2.0, 0.5, 30.0, h.freezing_k + 0.5];
    let next = settle(false, cell, &h);
    assert!(next[0] > 0.0 && next[0] < 2.0 && next[1] < 0.5);
    assert_eq!(next[3], h.freezing_k);
    let before = energy(false, [0.0, 0.0, 0.0, cell[3]]) - 2.0 * h.ice_latent - 15.0 * h.fusion;
    assert!((energy(true, next) - before).abs() <= 1e-12 * before.abs());
}

/// A rotation about a tilted axis crosses many edges at a small angle, where
/// rounding could make both sides of an edge send. The ice, its cover, and
/// its snow stay, and no cell keeps ice with no cover.
#[test]
fn the_drift_keeps_the_ice_in_a_flow_along_the_edges() {
    let grid = Grid::new(32);
    let n = grid.len();
    let land: Vec<bool> = (0..n).map(|i| (i * 7919) % 13 == 0).collect();
    let axis = [0.3, -0.2, 0.93];
    let wind: Vec<Vector> = (0..n)
        .map(|i| {
            let r = grid.center(i);
            let c = [
                axis[1] * r[2] - axis[2] * r[1],
                axis[2] * r[0] - axis[0] * r[2],
                axis[0] * r[1] - axis[1] * r[0],
            ];
            c.map(|x| 40.0 * x)
        })
        .collect();
    let mut ice = band(&grid, -90.0, 90.0, 0.6);
    for i in 0..n {
        if land[i] {
            ice.h[i] = 0.0;
            ice.a[i] = 0.0;
        }
    }
    let before = totals(&grid, &ice);
    step(&grid, &land, &wind, &params(0.89), &mut ice, 200);
    let after = totals(&grid, &ice);
    for k in 0..3 {
        assert!(
            (after[k] - before[k]).abs() <= 1e-12 * before[k],
            "total {k}: {} against {}",
            after[k],
            before[k]
        );
    }
    for i in 0..n {
        assert!(ice.h[i] <= 0.0 || ice.a[i] > 0.0, "cell {i}");
        assert!(!land[i] || ice.h[i] == 0.0, "land cell {i}");
    }
}

/// The 10 m wind of a month of the SD model on the Earth drives compact
/// packs around both poles for a year. The ice and its snow stay, the share
/// stays below the largest share, no ice crosses a coast, and the packs
/// move.
#[test]
fn the_wind_of_the_sd_model_moves_the_packs_and_keeps_the_ice() {
    use isotherm_sim::preview::PreviewModel;
    let world = isotherm_import::earth().unwrap();
    let mut model = PreviewModel::new(&world, 32);
    model.run(u64::from(isotherm_sim::STEPS_PER_MONTH));
    let grid = model.grid().clone();
    let land = model.land().to_vec();
    let wind = model.air().wind().to_vec();
    let mut ice = band(&grid, 60.0, 90.0, 0.89);
    let south = band(&grid, -90.0, -60.0, 0.89);
    for i in 0..grid.len() {
        if land[i] {
            ice.h[i] = 0.0;
            ice.a[i] = 0.0;
        } else if south.a[i] > 0.0 {
            ice.h[i] = south.h[i];
            ice.a[i] = south.a[i];
        }
    }
    let h0 = ice.h.clone();
    let before = totals(&grid, &ice);
    step(&grid, &land, &wind, &params(0.89), &mut ice, 365);
    let after = totals(&grid, &ice);
    for k in 0..3 {
        assert!(
            (after[k] - before[k]).abs() <= 1e-9 * before[k],
            "total {k}: {} against {}",
            after[k],
            before[k]
        );
    }
    let mut changed = 0.0;
    for i in 0..grid.len() {
        assert!(ice.a[i] <= 0.89 + 1e-12, "cell {i}: {}", ice.a[i]);
        assert!(!land[i] || ice.h[i] == 0.0, "land cell {i}");
        changed += grid.area(i) * (ice.h[i] - h0[i]).abs();
    }
    assert!(changed > 0.05 * before[0], "{} of {}", changed, before[0]);
}

/// A step of the SD model moves its sea ice with its own wind: the change
/// that the drift makes in a step is the change of the drift of that wind.
#[test]
fn a_step_of_the_sd_model_drifts_its_ice_with_its_wind() {
    use isotherm_sim::Params;
    use isotherm_sim::preview::PreviewModel;
    let world = isotherm_import::earth().unwrap();
    let mut start = PreviewModel::new(&world, 16);
    start.run(u64::from(isotherm_sim::STEPS_PER_YEAR));
    let still = Params {
        ice_drift_factor: 0.0,
        ..Params::earth()
    };
    let mut moving = PreviewModel::restore(&world, start.snapshot()).unwrap();
    let mut fixed = PreviewModel::restore_with_params(&world, start.snapshot(), still).unwrap();
    moving.step();
    fixed.step();
    let grid = fixed.grid().clone();
    let (a, b) = (moving.state(), fixed.state());
    // The drift of the wind of the step, from the state without the drift.
    let p = Params::earth();
    let drift = DriftParams {
        factor: p.ice_drift_factor,
        angle: p.ice_drift_angle_deg.to_radians(),
        max_fraction: p.max_ice_fraction,
        radius_m: 6.371e6,
    };
    let (mut h, mut f, mut snow, mut g) = (
        b.ice.clone(),
        b.ice_fraction.clone(),
        b.snow.clone(),
        b.ground.clone(),
    );
    let stride = isotherm_sim::model::SNOW_BANDS;
    Drift::default().step(
        &grid,
        fixed.land(),
        moving.air().wind(),
        &drift,
        moving.dt_s(),
        &mut h,
        &mut f,
        &mut snow,
        stride,
        &mut g,
    );
    let pairs: Vec<(f64, f64)> = (0..grid.len())
        .filter(|&i| b.ice[i] > 0.0 || a.ice[i] > 0.0)
        .map(|i| (a.ice[i] - b.ice[i], h[i] - b.ice[i]))
        .collect();
    assert!(pairs.len() > 30, "{}", pairs.len());
    let dot: f64 = pairs.iter().map(|(x, y)| x * y).sum();
    let xx: f64 = pairs.iter().map(|(x, _)| x * x).sum();
    let yy: f64 = pairs.iter().map(|(_, y)| y * y).sum();
    let r = dot / (xx * yy).sqrt();
    assert!(yy > 0.0 && r > 0.95, "correlation {r}");
}

/// A value that is not finite in a cell that the ice flows into, or that
/// the ice leaves, stays for the check of the run.
#[test]
fn a_value_that_is_not_finite_stays_through_the_drift() {
    let grid = Grid::new(16);
    let land = vec![false; grid.len()];
    let wind = east_wind(&grid, 20.0);
    let p = params(1.0);
    let start = band(&grid, 55.0, 80.0, 0.5);
    let cell = (0..grid.len())
        .find(|&i| (64.0..70.0).contains(&lat(grid.center(i))))
        .unwrap();
    for bad in [f64::NAN, f64::NEG_INFINITY, f64::INFINITY] {
        for field in 0..4 {
            let mut ice = Ice {
                h: start.h.clone(),
                a: start.a.clone(),
                snow: start.snow.clone(),
                ts: start.ts.clone(),
            };
            match field {
                0 => ice.h[cell] = bad,
                1 => ice.a[cell] = bad,
                2 => ice.snow[2 * cell] = bad,
                _ => ice.ts[cell] = bad,
            }
            step(&grid, &land, &wind, &p, &mut ice, 1);
            let kept = [ice.h[cell], ice.a[cell], ice.snow[2 * cell], ice.ts[cell]];
            assert!(
                kept[field].to_bits() == bad.to_bits(),
                "field {field}, value {bad}: {kept:?}"
            );
        }
    }
}

#[test]
fn settling_keeps_a_snow_that_is_not_finite() {
    use isotherm_sim::ice_drift::{Heat, settle};
    let h = Heat {
        freezing_k: 271.35,
        air_capacity: 1.0e7,
        ocean_capacity: 2.0e8,
        ice_latent: 917.0 * 3.34e5,
        fusion: 3.34e5,
    };
    let left = settle(true, [0.0, 0.0, f64::NAN, 250.0], &h);
    assert!(left[2].is_nan(), "{left:?}");
}
