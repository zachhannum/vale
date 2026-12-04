//! The Ekman transport, the gyres, and the shown current of the sea.

#![allow(clippy::needless_range_loop)]

use isotherm_sim::circulation::{Circulation, east_north};
use isotherm_sim::grid::{Vector, dot, scale};
use isotherm_sim::ocean::Water;
use isotherm_sim::{Grid, Params, Setup};
use isotherm_world::{Planet, World};

const FACE: usize = 16;

/// An ocean planet with its grid and setup.
fn ocean() -> (Grid, Setup) {
    let mut world = World::flat("Ocean", Planet::earth(), 16);
    world.terrain.sea_level_m = 100.0;
    let grid = Grid::new(FACE);
    let setup = Setup::new(&world, &grid, Params::earth());
    (grid, setup)
}

/// A westerly stress of `tau` N/m² between 30° and 60° of latitude in each
/// hemisphere.
fn westerlies(grid: &Grid, tau: f64) -> Vec<Vector> {
    (0..grid.len())
        .map(|i| {
            let lat = grid.lat_lon(i).0.to_degrees().abs();
            let (east, _) = east_north(grid.center(i));
            if (30.0..60.0).contains(&lat) {
                scale(east, tau)
            } else {
                [0.0; 3]
            }
        })
        .collect()
}

#[test]
fn the_ekman_transport_carries_heat_toward_the_equator_and_keeps_it() {
    let (grid, setup) = ocean();
    let n = grid.len();
    let freezing = setup.params.freezing_k;
    let mut circulation = Circulation::new(&grid, &setup, &vec![288.0; n]);
    circulation.set_stress(&grid, &setup, &westerlies(&grid, 0.1));
    // The Ekman transport of a westerly stress runs toward the equator, at
    // τ / (ρ f) far from the equator.
    let mut checked = 0;
    for i in 0..n {
        let (lat, _) = grid.lat_lon(i);
        if lat.to_degrees().abs() > 35.0 && lat.to_degrees().abs() < 55.0 {
            let (_, north) = east_north(grid.center(i));
            let m = dot(circulation.ekman()[i], north);
            let f = 2.0 * setup.omega * lat.sin();
            let expected = -0.1 / (1025.0 * f);
            assert!(
                (m - expected).abs() < 0.02 * expected.abs(),
                "{m} {expected}"
            );
            checked += 1;
        }
    }
    assert!(checked > 0);
    // A temperature that falls toward the poles.
    let mut t: Vec<f64> = (0..n)
        .map(|i| freezing + 30.0 * grid.lat_lon(i).0.cos().powi(2))
        .collect();
    let water = vec![Water::Open; n];
    let heat = |t: &[f64]| -> f64 { (0..n).map(|i| t[i] * grid.area(i)).sum() };
    let band = |t: &[f64]| -> f64 {
        (0..n)
            .filter(|&i| grid.lat_lon(i).0.to_degrees().abs() > 45.0)
            .map(|i| t[i] * grid.area(i))
            .sum()
    };
    let (total, polar) = (heat(&t), band(&t));
    let mut frozen = vec![0.0; n];
    for _ in 0..10 {
        circulation.advect(
            &grid,
            &water,
            freezing,
            setup.params.ocean_capacity,
            setup.dt,
            &mut t,
            &mut frozen,
        );
    }
    assert!(
        ((heat(&t) - total) / total).abs() < 1e-12,
        "the heat is kept"
    );
    assert!(band(&t) < polar, "the cold water moves toward the poles");
}

#[test]
fn the_shown_current_is_the_ekman_current_at_the_depth_of_the_drogues() {
    use isotherm_sim::circulation::drogue_current;
    // A stress of 0.1 N/m² toward the east at 30° N: 0.065 u* / √f, 55° to
    // the right of the stress (Ralph and Niiler 1999).
    let lat = 30f64.to_radians();
    let c = [lat.cos(), 0.0, lat.sin()];
    let (east, north) = east_north(c);
    let f = 2.0 * 7.292e-5 * lat.sin();
    let u = drogue_current(scale(east, 0.1 / 1025.0), c, f);
    let speed = dot(u, u).sqrt();
    // |f| includes the drag of 1e-5 1/s of Codron (2012).
    let reach = (f * f + 1e-10).sqrt();
    let expected = 0.065 * (0.1f64 / 1025.0).sqrt() / reach.sqrt();
    assert!((speed - expected).abs() < 1e-9, "{speed} {expected}");
    let angle = dot(u, north).atan2(dot(u, east)).to_degrees();
    let turn = 55.0 * f / reach;
    assert!((angle + turn).abs() < 1e-6, "{angle}");
    // In the south, the current turns to the left.
    let s = [lat.cos(), 0.0, -lat.sin()];
    let (east, north) = east_north(s);
    let u = drogue_current(scale(east, 0.1 / 1025.0), s, -f);
    let angle = dot(u, north).atan2(dot(u, east)).to_degrees();
    assert!((angle - turn).abs() < 1e-6, "{angle}");
    // At the equator, the current runs with the stress.
    let e = [1.0, 0.0, 0.0];
    let (east, north) = east_north(e);
    let u = drogue_current(scale(east, -0.05 / 1025.0), e, 0.0);
    assert!(dot(u, east) < 0.0 && dot(u, north).abs() < 1e-12);
}

/// An ocean planet with a continent along one meridian from 70° N to 35° S,
/// and a cap of land south of 65° S, with westerlies of 0.1 N/m² over the
/// sea between them.
fn channel(tau: f64) -> (Grid, Setup, Circulation) {
    let (grid, mut setup) = ocean();
    for i in 0..grid.len() {
        let (lat, lon) = grid.lat_lon(i);
        let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
        setup.land[i] = lat < -65.0 || (lon.abs() < 20.0 && (-35.0..70.0).contains(&lat));
    }
    let n = grid.len();
    let stress: Vec<Vector> = (0..n)
        .map(|i| {
            let lat = grid.lat_lon(i).0.to_degrees();
            let (east, _) = east_north(grid.center(i));
            if (-60.0..-40.0).contains(&lat) {
                scale(east, tau)
            } else {
                [0.0; 3]
            }
        })
        .collect();
    let mut circulation = Circulation::new(&grid, &setup, &vec![288.0; n]);
    circulation.set_stress(&grid, &setup, &stress);
    (grid, setup, circulation)
}

#[test]
fn the_water_flows_around_an_island_with_a_constant_streamfunction() {
    let (grid, setup, circulation) = channel(0.1);
    let gyres = circulation.gyres();
    let islands = gyres.islands();
    assert_eq!(islands.len(), 1, "the cap is the one island");
    let (cap, cells) = islands[0];
    assert!(cells > 0);
    // The streamfunction is the constant of the island on each of its
    // cells, and 0 on the continent.
    let g = gyres.grid();
    let psi = circulation.streamfunction();
    for i in 0..g.len() {
        let (lat, lon) = g.lat_lon(i);
        let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
        if lat < -66.0 {
            assert_eq!(psi[i], cap);
        } else if lon.abs() < 18.0 && (-33.0..68.0).contains(&lat) {
            assert_eq!(psi[i], 0.0);
        }
    }
    // The westerlies drive a current east through the gap between the two
    // landmasses, in each of its longitudes.
    assert!(
        cap.abs() > 1e6,
        "the transport through the gap {cap:.3e} m³/s"
    );
    let n = grid.len();
    let mut east_flow = vec![0.0; 36];
    for i in 0..n {
        let (lat, lon) = grid.lat_lon(i);
        let lat_deg = lat.to_degrees();
        if setup.land[i] || !(-55.0..-45.0).contains(&lat_deg) {
            continue;
        }
        let c = grid.center(i);
        let f = 2.0 * setup.omega * c[2];
        let (east, _) = east_north(c);
        let tau = scale(east, 0.1 / 1025.0);
        let ekman = isotherm_sim::circulation::drogue_current(tau, c, f);
        let gyre = dot(circulation.current()[i], east) - dot(ekman, east);
        let bin = ((lon.to_degrees() + 180.0) / 10.0) as usize;
        east_flow[bin.min(35)] += gyre;
    }
    assert!(
        east_flow.iter().all(|&u| u > 0.0),
        "the current runs east at each longitude: {east_flow:?}"
    );
    // The stress in the other direction reverses the flow.
    let (_, _, back) = channel(-0.1);
    let (other, _) = back.gyres().islands()[0];
    assert!((other + cap).abs() < 1e-6 * cap.abs(), "{other} {cap}");
}

/// The gyres of the settled Earth at grid 128 from the warm state
/// `DIAG_WARM`: the constant of each large island, the transport through the
/// Drake Passage, and the time of a solve.
#[test]
#[ignore = "manual: warm state at 128"]
fn manual_warm_gyres() {
    let path = std::env::var("DIAG_WARM").expect("DIAG_WARM");
    let state = isotherm_store::load_warm_state(std::path::Path::new(&path))
        .unwrap()
        .expect("a warm state");
    let world = isotherm_import::earth().unwrap();
    let model = if state.face_size < 64 {
        isotherm_sim::Model::restore(&world, state).unwrap()
    } else {
        isotherm_sim::Model::restore_with_core(&world, state, Some(16)).unwrap()
    };
    let stress = model.circulation().stress().to_vec();
    let mut circulation = Circulation::new(model.grid(), model.setup(), &vec![288.0; stress.len()]);
    let start = std::time::Instant::now();
    circulation.set_stress(model.grid(), model.setup(), &stress);
    let gyres = circulation.gyres();
    eprintln!(
        "solve {:.2} s, {} iterations, face {}",
        start.elapsed().as_secs_f64(),
        gyres.iterations(),
        gyres.grid().n()
    );
    let g = gyres.grid();
    let psi = circulation.streamfunction();
    let at = |lat: f64, lon: f64| -> f64 {
        let (la, lo) = (lat.to_radians(), lon.to_radians());
        psi[g.cell_of([la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()])]
    };
    let antarctica = at(-85.0, 0.0);
    let america = at(-15.0, -55.0);
    let australia = at(-25.0, 135.0);
    eprintln!(
        "Antarctica {:.1} Sv, South America {:.1} Sv, Australia {:.1} Sv, Drake {:.1} Sv",
        antarctica / 1e6,
        america / 1e6,
        australia / 1e6,
        (antarctica - america) / 1e6
    );
    for (value, cells) in gyres.islands() {
        if cells > 50 {
            eprintln!("island of {cells} cells: {:.1} Sv", value / 1e6);
        }
    }
    // The yearly mean speed of the drogue current is in the checks; here
    // the mean speed of this month.
    let (mut sum, mut area) = (0.0, 0.0);
    for (i, c) in circulation.current().iter().enumerate() {
        if !model.setup().land[i] {
            sum += dot(*c, *c).sqrt() * model.grid().area(i);
            area += model.grid().area(i);
        }
    }
    eprintln!("mean speed {:.3} m/s", sum / area);
    {
        let tr = circulation.transport();
        let big = tr.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
        let (mut count, mut worst, mut coast) = (0, 0.0f64, 0);
        for i in 0..tr.len() {
            if model.setup().land[i] {
                continue;
            }
            let d: f64 = tr[i].iter().sum();
            if d.abs() > 1e-6 * big {
                count += 1;
                worst = worst.max(d.abs());
                if model
                    .grid()
                    .edges(i)
                    .iter()
                    .any(|e| model.setup().land[e.neighbor as usize])
                {
                    coast += 1;
                }
            }
        }
        eprintln!(
            "divergent cells {count} ({coast} on a coast), worst {worst:.3e} of {big:.3e} m³/s"
        );
    }
    let (_, substeps) = circulation.inflow();
    eprintln!("sub-steps {substeps}");
    let setup = model.setup();
    // The heat that one day of the advection gains or loses, over the open
    // sea, in W/m².
    let n = model.grid().len();
    let state = model.state();
    let water: Vec<Water> = (0..n)
        .map(|i| {
            if setup.land[i] {
                Water::Land
            } else if state.ice[i] > 0.0 {
                Water::Frozen
            } else {
                Water::Open
            }
        })
        .collect();
    let mut t = state.temperature.clone();
    let mut frozen = vec![0.0; n];
    let capacity = setup.params.ocean_capacity;
    let heat = |t: &[f64], frozen: &[f64]| -> f64 {
        (0..n)
            .filter(|&i| water[i] != Water::Land)
            .map(|i| {
                let a = model.grid().area(i);
                if water[i] == Water::Open {
                    capacity * t[i] * a
                } else {
                    frozen[i] * setup.dt * a
                }
            })
            .sum()
    };
    let sea: f64 = (0..n)
        .filter(|&i| !setup.land[i])
        .map(|i| model.grid().area(i))
        .sum();
    let before = heat(&t, &frozen);
    circulation.advect(
        model.grid(),
        &water,
        setup.params.freezing_k,
        capacity,
        setup.dt,
        &mut t,
        &mut frozen,
    );
    eprintln!(
        "heat of the advection {:.3} W/m²",
        (heat(&t, &frozen) - before) / (sea * setup.dt)
    );
    // The parts of the current: the Ekman current at the depth of the
    // drogues, and the rest from the gyres.
    let (mut ekman, mut gyre) = (0.0, 0.0);
    let setup = model.setup();
    for (i, c) in circulation.current().iter().enumerate() {
        if setup.land[i] {
            continue;
        }
        let p = model.grid().center(i);
        let e = isotherm_sim::circulation::drogue_current(
            scale(stress[i], 1.0 / 1025.0),
            p,
            2.0 * setup.omega * p[2],
        );
        let g = isotherm_sim::grid::sub(*c, e);
        ekman += dot(e, e).sqrt() * model.grid().area(i);
        gyre += dot(g, g).sqrt() * model.grid().area(i);
    }
    eprintln!(
        "Ekman {:.3} m/s, gyres {:.3} m/s",
        ekman / area,
        gyre / area
    );
}

#[test]
fn the_transport_of_the_gyres_through_the_edges_has_no_divergence() {
    let (grid, setup, circulation) = channel(0.1);
    let transport = circulation.transport();
    let largest = transport
        .iter()
        .flatten()
        .fold(0.0f64, |m, x| m.max(x.abs()));
    assert!(largest > 1e5, "{largest}");
    for i in 0..grid.len() {
        if setup.land[i] {
            continue;
        }
        // Each cell keeps its water, and the two cells of an edge agree.
        let sum: f64 = transport[i].iter().sum();
        let coast = grid
            .edges(i)
            .iter()
            .any(|e| setup.land[e.neighbor as usize]);
        if !coast {
            assert!(sum.abs() < 1e-6 * largest, "cell {i}: {sum}");
        }
        for (k, e) in grid.edges(i).iter().enumerate() {
            let back = transport[e.neighbor as usize][e.back as usize];
            if !setup.land[e.neighbor as usize] {
                assert!((transport[i][k] + back).abs() < 1e-6 * largest);
            }
        }
    }
}

#[test]
fn the_return_flow_takes_the_weight_of_codron() {
    use isotherm_sim::circulation::return_weight;
    assert!((return_weight(0.0, 1.0) - 1.0 / 3.0).abs() < 1e-12);
    assert!((return_weight(1.0, 1.0) - 2.0 / 3.0).abs() < 1e-12);
    assert!((return_weight(1.0, 0.0) - 1.0).abs() < 1e-12);
    assert!((return_weight(0.0, 0.0) - 2.0 / 3.0).abs() < 1e-12);
}

#[test]
fn the_ekman_flow_into_a_coast_keeps_the_heat_and_stays_bounded() {
    // Westerlies push the Ekman transport toward the equator, against a
    // coast of land along the equator.
    let (grid, mut setup) = ocean();
    let n = grid.len();
    for i in 0..n {
        setup.land[i] = grid.lat_lon(i).0.to_degrees().abs() < 10.0;
    }
    let freezing = setup.params.freezing_k;
    let mut circulation = Circulation::new(&grid, &setup, &vec![288.0; n]);
    circulation.set_stress(&grid, &setup, &westerlies(&grid, 0.2));
    let water: Vec<Water> = (0..n)
        .map(|i| {
            if setup.land[i] {
                Water::Land
            } else {
                Water::Open
            }
        })
        .collect();
    let mut t: Vec<f64> = (0..n)
        .map(|i| freezing + 30.0 * grid.lat_lon(i).0.cos().powi(2))
        .collect();
    let sea = |t: &[f64]| -> f64 {
        (0..n)
            .filter(|&i| !setup.land[i])
            .map(|i| (t[i] - freezing) * grid.area(i))
            .sum()
    };
    let (total, hottest) = (sea(&t), 30.0 + freezing);
    let mut frozen = vec![0.0; n];
    for _ in 0..360 {
        circulation.advect(
            &grid,
            &water,
            freezing,
            setup.params.ocean_capacity,
            setup.dt,
            &mut t,
            &mut frozen,
        );
    }
    assert!(((sea(&t) - total) / total).abs() < 1e-9, "the heat is kept");
    for i in 0..n {
        if !setup.land[i] {
            assert!(
                t[i] <= hottest + 1e-9 && t[i] >= freezing - 1e-9,
                "cell {i}: {}",
                t[i]
            );
        }
    }
}

#[test]
fn two_landmasses_that_touch_at_a_corner_are_one_island() {
    let (grid, mut setup) = ocean();
    let n = grid.len();
    // A continent, and two blocks of land that touch at one corner.
    let a = grid.index(0, 4, 4);
    let b = grid.index(0, 5, 5);
    for i in 0..n {
        setup.land[i] = grid.lat_lon(i).0.to_degrees() > 60.0 || i == a || i == b;
    }
    let circulation = Circulation::new(&grid, &setup, &vec![288.0; n]);
    let islands = circulation.gyres().islands();
    assert_eq!(islands.len(), 1, "{islands:?}");
    assert_eq!(islands[0].1, 2);
}
