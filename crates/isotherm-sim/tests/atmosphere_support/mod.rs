//! The worlds and the surfaces of the tests of `Atmosphere`.
#![allow(dead_code)]

use isotherm_sim::atmos::TILES;
use isotherm_sim::coupling::{CoreMeans, SurfaceBlocks};
use isotherm_sim::model::Params;
use isotherm_sim::{Grid, Setup};
use isotherm_world::{Planet, World};

pub const S0: f64 = 1361.0;
pub const DAY: f64 = 86_400.0;

/// A world of sea over the whole surface with the Earth planet that `edit`
/// changes.
pub fn ocean_world(edit: impl FnOnce(&mut Planet)) -> World {
    let mut planet = Planet::earth();
    edit(&mut planet);
    let mut world = World::flat("Ocean", planet, 16);
    world.terrain.sea_level_m = 100.0;
    world
}

/// A world of land over the whole surface.
pub fn land_world(edit: impl FnOnce(&mut Planet)) -> World {
    let mut planet = Planet::earth();
    edit(&mut planet);
    let mut world = World::flat("Land", planet, 16);
    world.terrain.sea_level_m = -100.0;
    world
}

pub fn setup_of(world: &World, grid: &Grid) -> Setup {
    Setup::new(world, grid, Params::earth())
}

/// The mean flux of the star over a year at the latitude, in W/m²: `S0 / 4`
/// times the second Legendre polynomial of North (1975).
pub fn annual_insolation(lat: f64) -> f64 {
    let p2 = 0.5 * (3.0 * lat.sin().powi(2) - 1.0);
    S0 / 4.0 * (1.0 - 0.477 * p2)
}

/// The Earth surface of sea at the temperature `sst(lat, lon)` and the
/// insolation `sun(lat, lon)`, split in the two bands of the world. The
/// capacity of the sea is huge, so the temperature stays.
pub fn sea_surface(
    setup: &Setup,
    grid: &Grid,
    sst: impl Fn(f64, f64) -> f64,
    sun: impl Fn(f64, f64) -> f64,
) -> SurfaceBlocks {
    let mut s = SurfaceBlocks::new(grid.len());
    for i in 0..grid.len() {
        let (lat, lon) = grid.lat_lon(i);
        for t in 0..TILES {
            s.share[i * TILES + t] = if t == 1 { 1.0 } else { 0.0 };
        }
        let j = i * TILES + 1;
        s.ts[j] = sst(lat, lon);
        s.albedo[2 * j] = 0.07;
        s.albedo[2 * j + 1] = 0.07;
        s.ln_z0[j] = (3.21e-5_f64).ln();
        s.capacity[j] = 1e14;
        let q = sun(lat, lon);
        s.insolation[2 * i] = q * setup.visible;
        s.insolation[2 * i + 1] = q * (1.0 - setup.visible);
    }
    s
}

/// The sea surface temperature of the APE experiment "control" of Neale and
/// Hoskins (2000), in K.
pub fn ape_sst(lat: f64) -> f64 {
    if lat.abs() < std::f64::consts::PI / 3.0 {
        273.15 + 27.0 * (1.0 - (3.0 * lat / 2.0).sin().powi(2))
    } else {
        273.15
    }
}

/// The mean of a field over the cells of a latitude band, weighted by area.
pub fn band_mean(grid: &Grid, field: &[f64], lat0: f64, lat1: f64) -> f64 {
    let (mut s, mut w) = (0.0, 0.0);
    for i in 0..grid.len() {
        let lat = grid.lat_lon(i).0.to_degrees();
        if lat >= lat0 && lat < lat1 {
            s += field[i] * grid.area(i);
            w += grid.area(i);
        }
    }
    s / w
}

pub fn global_mean(grid: &Grid, field: &[f64]) -> f64 {
    band_mean(grid, field, -91.0, 91.0)
}

/// The zonal means of a cell field in bands of `width` degrees, from the
/// south, with `NaN` where a band has no cell.
pub fn zonal(grid: &Grid, field: &[f64], width: f64) -> Vec<f64> {
    let bands = (180.0 / width).round() as usize;
    let mut sum = vec![0.0; bands];
    let mut w = vec![0.0; bands];
    for i in 0..grid.len() {
        let lat = grid.lat_lon(i).0.to_degrees();
        let b = (((lat + 90.0) / width) as usize).min(bands - 1);
        sum[b] += field[i] * grid.area(i);
        w[b] += grid.area(i);
    }
    (0..bands)
        .map(|b| if w[b] > 0.0 { sum[b] / w[b] } else { f64::NAN })
        .collect()
}

/// The mean of the fields of a list of means at a core cell, for the
/// averages over many model steps.
pub struct Accumulator {
    pub count: f64,
    pub means: CoreMeans,
}
