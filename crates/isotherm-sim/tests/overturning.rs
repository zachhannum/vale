//! The overturning circulation of the sea.

use isotherm_sim::ocean::Water;
use isotherm_sim::overturning::Overturning;
use isotherm_sim::{Grid, Params, Setup};
use isotherm_world::{Planet, World};

const RHO_C: f64 = 1025.0 * 3990.0;

/// A sea of 3,000 m over the whole planet, with its overturning set from a
/// sea surface temperature that is warm at the equator.
fn sea() -> (Grid, Setup, Overturning, Vec<f64>) {
    let grid = Grid::new(16);
    let mut world = World::flat("Sea", Planet::earth(), 16);
    world.terrain.sea_level_m = 3000.0;
    let setup = Setup::new(&world, &grid, Params::earth());
    let n = grid.len();
    let sst: Vec<f64> = (0..n)
        .map(|i| 28.0 * grid.lat_lon(i).0.cos().powi(2) - 1.8)
        .collect();
    let mut overturning = Overturning::new(&grid, &setup);
    overturning.update_from_months(&grid, &setup, &[(sst.clone(), vec![0.0; n])]);
    (grid, setup, overturning, sst)
}

#[test]
fn the_water_sinks_at_the_cold_poles_and_the_overturning_carries_heat_to_them() {
    let (grid, setup, mut overturning, sst) = sea();
    let n = grid.len();
    let lat = |i: usize| grid.lat_lon(i).0.to_degrees();
    // Each hemisphere sinks the overturning flow, near its pole.
    let sink = overturning.sinking().to_vec();
    for north in [true, false] {
        let total: f64 = (0..n)
            .filter(|&i| (lat(i) >= 0.0) == north)
            .map(|i| sink[i])
            .sum();
        assert!((total / setup.params.overturning_m3_s - 1.0).abs() < 1e-9);
    }
    assert!((0..n).all(|i| sink[i] == 0.0 || lat(i).abs() > 60.0));

    let water = vec![Water::Open; n];
    let start: Vec<f64> = sst.iter().map(|t| t + 273.15).collect();
    let mut t = start.clone();
    let mut heat = vec![0.0; n];
    let dt = setup.dt;
    overturning.advect(&grid, &setup, &water, dt, &mut t, &mut heat);

    // The heat of the mixed layer changes by the deep water that rises,
    // at the freezing point in the first step, less the water that sinks.
    let a2 = setup.radius_m * setup.radius_m;
    let capacity = setup.air_capacity + setup.params.ocean_capacity;
    let change: f64 = (0..n)
        .map(|i| grid.area(i) * a2 * capacity * (t[i] - start[i]) / dt)
        .sum();
    let total_sink: f64 = sink.iter().sum();
    let exchange = RHO_C
        * (total_sink * setup.params.freezing_k - (0..n).map(|i| sink[i] * t[i]).sum::<f64>());
    assert!(
        (change - exchange).abs() < 1e-9 * exchange.abs(),
        "{change} {exchange}"
    );

    // The polar caps warm, and the tropics cool.
    let mean = |values: &[f64], keep: &dyn Fn(f64) -> bool| {
        let (mut s, mut a) = (0.0, 0.0);
        for i in (0..n).filter(|&i| keep(lat(i))) {
            s += values[i] * grid.area(i);
            a += grid.area(i);
        }
        s / a
    };
    let polar = |l: f64| l.abs() > 60.0;
    let tropical = |l: f64| l.abs() < 20.0;
    assert!(mean(&t, &polar) > mean(&start, &polar));
    assert!(mean(&t, &tropical) < mean(&start, &tropical));
}

#[test]
fn water_at_the_temperature_of_the_deep_sea_stays_at_it() {
    let (grid, setup, mut overturning, _) = sea();
    let n = grid.len();
    let water = vec![Water::Open; n];
    let mut t = vec![setup.params.freezing_k; n];
    let mut heat = vec![0.0; n];
    overturning.advect(&grid, &setup, &water, setup.dt, &mut t, &mut heat);
    for v in t {
        assert!((v - setup.params.freezing_k).abs() < 1e-9);
    }
}

#[test]
fn heat_that_flows_into_a_frozen_cell_melts_its_ice() {
    let (grid, setup, mut overturning, sst) = sea();
    let n = grid.len();
    let lat = |i: usize| grid.lat_lon(i).0.to_degrees();
    let water: Vec<Water> = (0..n)
        .map(|i| {
            if lat(i).abs() > 50.0 && lat(i).abs() < 60.0 {
                Water::Frozen
            } else {
                Water::Open
            }
        })
        .collect();
    let mut t: Vec<f64> = sst.iter().map(|t| t + 273.15).collect();
    let mut heat = vec![0.0; n];
    overturning.advect(&grid, &setup, &water, setup.dt, &mut t, &mut heat);
    assert!((0..n).all(|i| heat[i] > -1e-9));
    assert!((0..n).any(|i| water[i] == Water::Frozen && heat[i] > 0.0));
    assert!((0..n).all(|i| water[i] == Water::Frozen || heat[i] == 0.0));
}
