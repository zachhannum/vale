//! The salinity and the overturning circulation of the sea.

#![allow(clippy::needless_range_loop)]

use isotherm_sim::circulation::{Circulation, east_north};
use isotherm_sim::grid::scale;
use isotherm_sim::ocean::Water;
use isotherm_sim::overturning::{DEEP_MARGIN, FLOW_LAW, OPEN_COVER, Overturning, density};
use isotherm_sim::{Grid, Params, Setup};

const FACE: usize = 16;

fn earth() -> (Grid, Setup) {
    let world = isotherm_import::earth().unwrap();
    let grid = Grid::new(FACE);
    let setup = Setup::new(&world, &grid, Params::earth());
    (grid, setup)
}

/// The latitude and the longitude of cell `i`, in degrees, with the
/// longitude from 0 to 360.
fn lat_lon(grid: &Grid, i: usize) -> (f64, f64) {
    let (lat, lon) = grid.lat_lon(i);
    (lat.to_degrees(), lon.to_degrees().rem_euclid(360.0))
}

/// A surface temperature in °C that falls toward the poles.
fn sst(grid: &Grid) -> Vec<f64> {
    (0..grid.len())
        .map(|i| -1.0 + 28.0 * grid.lat_lon(i).0.cos().powi(2))
        .collect()
}

/// A salinity in g/kg of 35, with a North Pacific of `pacific` and a
/// North Atlantic of 35.5.
fn salt(grid: &Grid, pacific: f64) -> Vec<f64> {
    (0..grid.len())
        .map(|i| {
            let (lat, lon) = lat_lon(grid, i);
            if lat > 40.0 && (120.0..250.0).contains(&lon) {
                pacific
            } else if lat > 40.0 && !(20.0..280.0).contains(&lon) {
                35.5
            } else {
                35.0
            }
        })
        .collect()
}

/// A westerly stress of 0.1 N/m² between 30° and 60° of latitude.
fn westerlies(grid: &Grid) -> Vec<[f64; 3]> {
    (0..grid.len())
        .map(|i| {
            let lat = grid.lat_lon(i).0.to_degrees().abs();
            let (east, _) = east_north(grid.center(i));
            if (30.0..60.0).contains(&lat) {
                scale(east, 0.1)
            } else {
                [0.0; 3]
            }
        })
        .collect()
}

/// The overturning of the Earth from the salinity `salt`, the surface
/// temperature `sst`, and the ice cover `cover`.
fn sinking(grid: &Grid, setup: &Setup, salt: &[f64], sst: &[f64], cover: &[f64]) -> Overturning {
    let mut o = Overturning::new(grid, setup);
    o.set_salt(salt, salt);
    o.set_sinking(grid, setup, sst, cover);
    o
}

/// The mean density of the surface water of the sea between 25° S and
/// 35° S.
fn south_end(grid: &Grid, setup: &Setup, salt: &[f64], sst: &[f64]) -> f64 {
    let (mut sum, mut area) = (0.0, 0.0);
    for i in (0..grid.len()).filter(|&i| !setup.land[i]) {
        let lat = lat_lon(grid, i).0;
        if (-35.0..=-25.0).contains(&lat) {
            sum += density(sst[i], salt[i]) * grid.area(i);
            area += grid.area(i);
        }
    }
    sum / area
}

#[test]
fn the_salt_of_the_sea_closes_exactly() {
    let (grid, setup) = earth();
    let n = grid.len();
    let mut circulation = Circulation::new(&grid, &setup, &vec![288.0; n]);
    circulation.set_stress(&grid, &setup, &westerlies(&grid));
    let mut o = Overturning::new(&grid, &setup);
    let start = salt(&grid, 33.0);
    o.set_salt(&start, &vec![34.9; n]);
    let mix_m = setup.params.ocean_capacity / (1025.0 * 3990.0);
    let total = |o: &Overturning| -> f64 {
        let (s, d, _) = o.salt();
        (0..n)
            .filter(|&i| !setup.land[i])
            .map(|i| (mix_m * s[i] + setup.params.ocean_deep_m * d[i]) * grid.area(i))
            .sum()
    };
    let before = total(&o);
    // Rain, evaporation, runoff, and ice that differ from cell to cell.
    let wave = |i: usize, k: f64| (i as f64 * k).sin();
    let precip: Vec<f64> = (0..n).map(|i| 3.0 + 2.0 * wave(i, 0.7)).collect();
    let evap: Vec<f64> = (0..n).map(|i| 3.5 + 2.0 * wave(i, 1.3)).collect();
    let runoff: Vec<f64> = (0..n).map(|i| 1.0 + wave(i, 0.3)).collect();
    let ice: Vec<f64> = (0..n).map(|i| (wave(i, 0.9)).max(0.0)).collect();
    for _ in 0..5 {
        o.add_fresh(&setup, &precip, &evap, &runoff, &ice);
    }
    let cover = vec![0.0; n];
    o.month_end(&grid, &setup, circulation.rates(), &sst(&grid), &cover);
    assert!(o.salt().0.iter().zip(&start).any(|(a, b)| a != b));
    assert!(
        ((total(&o) - before) / before).abs() < 1e-12,
        "the salt is kept"
    );
}

#[test]
fn the_sinking_moves_heat_and_keeps_it() {
    let (grid, setup) = earth();
    let n = grid.len();
    let freezing = setup.params.freezing_k;
    let mut circulation = Circulation::new(&grid, &setup, &vec![288.0; n]);
    let sst = sst(&grid);
    let o = circulation.overturning_mut();
    o.set_salt(&salt(&grid, 33.0), &vec![35.0; n]);
    o.set_sinking(&grid, &setup, &sst, &vec![0.0; n]);
    assert!(
        circulation.overturning().total()[0] > 1e6,
        "the north sinks"
    );
    circulation.set_stress(&grid, &setup, &vec![[0.0; 3]; n]);
    let mut t: Vec<f64> = sst.iter().map(|t| t + 273.15).collect();
    let mut deep: Vec<f64> = t.iter().map(|t| (t + 2.0 * freezing) / 3.0).collect();
    let (cs, cd) = (setup.params.ocean_capacity, circulation.deep_capacity());
    let heat = |t: &[f64], d: &[f64]| -> f64 {
        (0..n)
            .filter(|&i| !setup.land[i])
            .map(|i| (cs * t[i] + cd * d[i]) * grid.area(i))
            .sum()
    };
    let total = heat(&t, &deep);
    let water = vec![Water::Open; n];
    let mut frozen = vec![0.0; n];
    for _ in 0..10 {
        circulation.advect(
            &grid,
            &water,
            freezing,
            cs,
            setup.dt,
            &mut t,
            &mut deep,
            &mut frozen,
        );
    }
    assert!(
        ((heat(&t, &deep) - total) / total).abs() < 1e-12,
        "the heat is kept"
    );
}

#[test]
fn a_region_sinks_the_flow_law_times_the_mean_excess_of_its_dense_cells() {
    let (grid, setup) = earth();
    let n = grid.len();
    let (salt, sst) = (salt(&grid, 33.0), sst(&grid));
    let o = sinking(&grid, &setup, &salt, &sst, &vec![0.0; n]);
    let end = south_end(&grid, &setup, &salt, &sst);
    let (mut excess, mut area) = (0.0, 0.0);
    for i in (0..n).filter(|&i| o.sink()[i] > 0.0) {
        assert!(lat_lon(&grid, i).0 >= 45.0, "only the north sinks");
        let e = density(sst[i], salt[i]) - end;
        // Each cell sinks in proportion to its excess times its area.
        let share = o.sink()[i] / (e * grid.area(i));
        let first = o.sink().iter().position(|&s| s > 0.0).unwrap();
        let e0 = density(sst[first], salt[first]) - end;
        let first_share = o.sink()[first] / (e0 * grid.area(first));
        assert!((share / first_share - 1.0).abs() < 1e-9);
        excess += e * grid.area(i);
        area += grid.area(i);
    }
    assert!(area > 0.0);
    let north = o.total()[0];
    let law = FLOW_LAW * excess / area;
    assert!((north / law - 1.0).abs() < 1e-9, "{north} {law}");
    assert_eq!(o.total()[1], 0.0, "the south has a channel");
}

#[test]
fn no_cell_sinks_where_the_surface_is_lighter_than_the_reference() {
    let (grid, setup) = earth();
    let n = grid.len();
    let sst = sst(&grid);
    // A fresh North Pacific, as the observed 32.8 g/kg.
    let salt = salt(&grid, 32.8);
    let mut cover = vec![0.0; n];
    for i in 0..n {
        if lat_lon(&grid, i).0 > 70.0 {
            cover[i] = OPEN_COVER;
        }
    }
    let o = sinking(&grid, &setup, &salt, &sst, &cover);
    let end = south_end(&grid, &setup, &salt, &sst);
    let densest = (0..n)
        .filter(|&i| !setup.land[i] && lat_lon(&grid, i).0 >= 45.0 && cover[i] < OPEN_COVER)
        .map(|i| density(sst[i], salt[i]))
        .fold(f64::NEG_INFINITY, f64::max);
    let mut sinks = 0;
    for i in (0..n).filter(|&i| !setup.land[i]) {
        let rho = density(sst[i], salt[i]);
        let (lat, lon) = lat_lon(&grid, i);
        if o.sink()[i] > 0.0 {
            sinks += 1;
            assert!(rho > end, "denser than the far end");
            assert!(rho >= densest - DEEP_MARGIN, "near the densest water");
            assert!(cover[i] < OPEN_COVER, "open water");
        }
        if lat > 45.0 && (120.0..250.0).contains(&lon) {
            assert_eq!(o.sink()[i], 0.0, "the North Pacific does not sink");
        }
    }
    assert!(sinks > 0, "the North Atlantic sinks");
    // A sea that is lighter than its far end everywhere does not sink.
    let warm: Vec<f64> = (0..n)
        .map(|i| if lat_lon(&grid, i).0 > 0.0 { 25.0 } else { 0.0 })
        .collect();
    let o = sinking(&grid, &setup, &vec![35.0; n], &warm, &vec![0.0; n]);
    assert_eq!(o.total(), [0.0, 0.0]);
}
