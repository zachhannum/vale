//! The heat transport of the mixed layer of the ocean.

use isotherm_sim::Grid;
use isotherm_sim::ocean::{Ocean, Water};

#[test]
fn the_ocean_conserves_heat_and_no_heat_crosses_a_coast() {
    let grid = Grid::new(16);
    let n = grid.len();
    // Land north of 40°, ice south of −60°, and open water between, with a
    // warm band near the equator.
    let lat = |i: usize| grid.lat_lon(i).0.to_degrees();
    let water: Vec<Water> = (0..n)
        .map(|i| match lat(i) {
            l if l > 40.0 => Water::Land,
            l if l < -60.0 => Water::Frozen,
            _ => Water::Open,
        })
        .collect();
    let frozen_k = 271.35;
    let start: Vec<f64> = (0..n)
        .map(|i| 275.0 + 20.0 * (lat(i).to_radians().cos()))
        .collect();
    let mut t = start.clone();
    let capacity = vec![2.0e8; n];
    let mut heat = vec![0.0; n];
    let dt = 86_400.0;
    let k = 2.0e8 * 3.0e4 / 6.371e6f64.powi(2);
    let mut ocean = Ocean::new(&grid);
    ocean.diffuse(&grid, &water, k, &capacity, dt, frozen_k, &mut t, &mut heat);
    let mut before = 0.0;
    let mut after = 0.0;
    let mut to_ice = 0.0;
    for i in 0..n {
        match water[i] {
            Water::Open => {
                before += grid.area(i) * capacity[i] * start[i];
                after += grid.area(i) * capacity[i] * t[i];
            }
            Water::Land => assert_eq!(t[i], start[i]),
            Water::Frozen => to_ice += grid.area(i) * heat[i] * dt,
        }
    }
    assert!(to_ice > 0.0, "{to_ice}");
    assert!(
        ((after + to_ice) - before).abs() < 1e-9 * before,
        "{before} {after} {to_ice}"
    );
    // The warm water cools toward the ice.
    let warm = (0..n).find(|&i| lat(i).abs() < 3.0).unwrap();
    assert!(t[warm] < start[warm]);
}
