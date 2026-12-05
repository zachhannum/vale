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
    let mut deep: Vec<f64> = t.iter().map(|t| (2.0 * t + freezing) / 3.0).collect();
    let (cs, cd) = (setup.params.ocean_capacity, circulation.deep_capacity());
    let heat = |t: &[f64], d: &[f64]| -> f64 {
        (0..n).map(|i| (cs * t[i] + cd * d[i]) * grid.area(i)).sum()
    };
    let band = |t: &[f64]| -> f64 {
        (0..n)
            .filter(|&i| grid.lat_lon(i).0.to_degrees().abs() > 45.0)
            .map(|i| t[i] * grid.area(i))
            .sum()
    };
    let (total, polar) = (heat(&t, &deep), band(&t));
    let mut frozen = vec![0.0; n];
    for _ in 0..10 {
        circulation.advect(
            &grid,
            &water,
            freezing,
            setup.params.ocean_capacity,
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
    channel_with_depth(tau, |_, _| 4000.0)
}

/// The [`channel`] with the depth `depth(lat, lon)` of the sea, in m.
fn channel_with_depth(tau: f64, depth: impl Fn(f64, f64) -> f64) -> (Grid, Setup, Circulation) {
    let (grid, mut setup) = ocean();
    for i in 0..grid.len() {
        let (lat, lon) = grid.lat_lon(i);
        let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
        setup.land[i] = lat < -65.0 || (lon.abs() < 20.0 && (-35.0..70.0).contains(&lat));
        setup.sea_depth_m[i] = if setup.land[i] { 0.0 } else { depth(lat, lon) };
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

#[test]
fn a_shallow_strait_holds_back_the_flow_around_an_island() {
    let (_, _, deep) = channel(0.1);
    let (through_deep, _) = deep.gyres().islands()[0];
    // A shelf of 50 m between the cap and the continent.
    let (_, _, shallow) = channel_with_depth(0.1, |lat, _| if lat < -35.0 { 50.0 } else { 4000.0 });
    let (through_shallow, _) = shallow.gyres().islands()[0];
    assert!(through_deep > 1e6, "{through_deep:.3e} m³/s");
    assert!(
        through_shallow.abs() < 0.3 * through_deep,
        "the sill holds back the flow: {through_shallow:.3e} against {through_deep:.3e} m³/s"
    );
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
    let model = isotherm_sim::Model::restore(&world, state).unwrap();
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
    let mut deep = state.deep.clone();
    let cd = circulation.deep_capacity();
    let deep_heat = |d: &[f64]| -> f64 {
        (0..n)
            .filter(|&i| water[i] != Water::Land)
            .map(|i| cd * d[i] * model.grid().area(i))
            .sum()
    };
    let before = heat(&t, &frozen) + deep_heat(&deep);
    circulation.advect(
        model.grid(),
        &water,
        setup.params.freezing_k,
        capacity,
        setup.dt,
        &mut t,
        &mut deep,
        &mut frozen,
    );
    eprintln!(
        "heat of the advection {:.3} W/m²",
        (heat(&t, &frozen) + deep_heat(&deep) - before) / (sea * setup.dt)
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

/// The Ekman flow of westerlies of 0.2 N/m² against a coast of land along
/// the equator, on a grid of face size `face`, for `steps` steps. Returns
/// the largest heating of the surface layer of a cell next to the coast in
/// the first step, in W/m², and the change of the heat of the sea over the
/// steps, as a share of the heat above the freezing point. Checks that each
/// temperature stays between the coldest and the warmest at the start.
fn coast(face: usize, steps: usize) -> (f64, f64) {
    let mut world = World::flat("Ocean", Planet::earth(), 16);
    world.terrain.sea_level_m = 100.0;
    let grid = Grid::new(face);
    let mut setup = Setup::new(&world, &grid, Params::earth());
    let n = grid.len();
    for i in 0..n {
        setup.land[i] = grid.lat_lon(i).0.to_degrees().abs() < 10.0;
        setup.sea_depth_m[i] = if setup.land[i] { 0.0 } else { 4000.0 };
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
    let mut deep: Vec<f64> = t.iter().map(|t| (2.0 * t + freezing) / 3.0).collect();
    let (cs, cd) = (setup.params.ocean_capacity, circulation.deep_capacity());
    let sea = |t: &[f64], d: &[f64]| -> f64 {
        (0..n)
            .filter(|&i| !setup.land[i])
            .map(|i| (cs * (t[i] - freezing) + cd * (d[i] - freezing)) * grid.area(i))
            .sum()
    };
    let (lo, hi) = (freezing, freezing + 30.0);
    let total = sea(&t, &deep);
    let mut frozen = vec![0.0; n];
    let mut heating: f64 = 0.0;
    for step in 0..steps {
        let before = t.clone();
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
        if step == 0 {
            for i in 0..n {
                let coastal = !setup.land[i]
                    && grid
                        .edges(i)
                        .iter()
                        .any(|e| setup.land[e.neighbor as usize]);
                if coastal {
                    heating = heating.max((cs * (t[i] - before[i]) / setup.dt).abs());
                }
            }
        }
    }
    for i in (0..n).filter(|&i| !setup.land[i]) {
        for v in [t[i], deep[i]] {
            assert!(
                v <= hi + 1e-9 && v >= lo - 1e-9,
                "face {face}, cell {i}: {v}"
            );
        }
    }
    (heating, (sea(&t, &deep) - total) / total)
}

#[test]
fn the_ekman_flow_into_a_coast_keeps_the_heat_and_stays_bounded() {
    let (coarse, kept_coarse) = coast(16, 360);
    let (fine, kept_fine) = coast(32, 360);
    eprintln!("coast heating {coarse:.1} W/m² at 16, {fine:.1} W/m² at 32");
    assert!(
        kept_coarse.abs() < 1e-9 && kept_fine.abs() < 1e-9,
        "the heat is kept"
    );
    // The heating next to the coast does not grow as the cells get smaller.
    assert!(
        fine <= 1.2 * coarse,
        "{fine:.1} W/m² at 32 against {coarse:.1} W/m² at 16"
    );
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

/// The northward heat transport of the sea by latitude, in PW, from the warm
/// state `DIAG_WARM`, split into the gyres, the Ekman flow, and the
/// diffusion. Also the heat that each part brings into the sea north of
/// 66°N, in W/m² of that sea, over the open water and under the ice.
#[test]
#[ignore = "manual: warm state"]
fn manual_warm_heat_transport() {
    let path = std::env::var("DIAG_WARM").expect("DIAG_WARM");
    let state = isotherm_store::load_warm_state(std::path::Path::new(&path))
        .unwrap()
        .expect("a warm state");
    let world = isotherm_import::earth().unwrap();
    let mut model = isotherm_sim::Model::restore(&world, state).unwrap();
    let months: usize = std::env::var("DIAG_MONTHS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let first = heat_budget(&model, months == 0);
    let mut mean = [[0.0; 4]; 16];
    for month in 0..months {
        for _ in 0..isotherm_sim::STEPS_PER_MONTH {
            model.step();
        }
        eprintln!("after month {}", month + 1);
        let rows = heat_budget(&model, false);
        for (m, r) in mean.iter_mut().zip(rows) {
            for (a, b) in m.iter_mut().zip(r) {
                *a += b / months as f64;
            }
        }
    }
    if months > 0 {
        eprintln!("mean of {months} months: lat total gyres ekman diffusion (PW)");
        for (k, r) in mean.iter().enumerate() {
            eprintln!(
                "{:4} {:6.2} {:6.2} {:6.2} {:6.2}",
                -70 + 10 * k as i32,
                r[0],
                r[1],
                r[2],
                r[3]
            );
        }
    }
    let _ = first;
}

/// Prints the heat budget of [`manual_warm_heat_transport`] for the state of
/// `model`, with the transport by latitude if `full`. Returns the total,
/// the gyres, the Ekman flow, and the diffusion at each 10° from 70° S.
fn heat_budget(model: &isotherm_sim::Model, full: bool) -> [[f64; 4]; 16] {
    use isotherm_sim::ocean::Ocean;
    let grid = model.grid();
    let setup = model.setup();
    let p = &setup.params;
    let n = grid.len();
    let st = model.state();
    let stress = model.circulation().stress().to_vec();
    let mut circulation = Circulation::new(grid, setup, &vec![288.0; n]);
    circulation.set_stress(grid, setup, &stress);
    let water: Vec<Water> = (0..n)
        .map(|i| {
            if setup.land[i] {
                Water::Land
            } else if st.ice[i] > 0.0 {
                Water::Frozen
            } else {
                Water::Open
            }
        })
        .collect();
    let capacity = p.ocean_capacity;
    let a2 = setup.radius_m * setup.radius_m;
    let value = |i: usize| -> f64 {
        if water[i] == Water::Open {
            st.temperature[i]
        } else {
            p.freezing_k
        }
    };
    // The convergence of each part in each cell, with the deep layer, in W.
    let cd = circulation.deep_capacity();
    let converge = |t: &[f64], d: &[f64], heat: &[f64]| -> Vec<f64> {
        (0..n)
            .map(|i| {
                let deep = cd * (d[i] - st.deep[i]) / setup.dt * grid.area(i) * a2;
                match water[i] {
                    Water::Land => 0.0,
                    Water::Open => {
                        capacity * (t[i] - st.temperature[i]) / setup.dt * grid.area(i) * a2 + deep
                    }
                    Water::Frozen => heat[i] * grid.area(i) * a2 + deep,
                }
            })
            .collect()
    };
    let mut t = st.temperature.clone();
    let mut d = st.deep.clone();
    let mut heat = vec![0.0; n];
    circulation.advect(
        grid,
        &water,
        p.freezing_k,
        capacity,
        setup.dt,
        &mut t,
        &mut d,
        &mut heat,
    );
    let advection = converge(&t, &d, &heat);
    let depth = capacity / (1025.0 * 3990.0);
    let transport = circulation.transport();
    let gyres: Vec<f64> = (0..n)
        .map(|i| {
            if water[i] == Water::Land {
                return 0.0;
            }
            let mut sum = 0.0;
            for (k, e) in grid.edges(i).iter().enumerate() {
                let j = e.neighbor as usize;
                if setup.land[j] {
                    continue;
                }
                let inflow =
                    (-transport[i][k]).max(0.0) * p.current_heat / (grid.area(i) * a2 * depth);
                sum += inflow * (value(j) - value(i));
            }
            sum * capacity * grid.area(i) * a2
        })
        .collect();
    let mut t = st.temperature.clone();
    let mut heat = vec![0.0; n];
    let mut ocean = Ocean::new(grid);
    ocean.diffuse(
        grid,
        &water,
        setup.ocean_conductance,
        &vec![capacity; n],
        setup.dt,
        p.freezing_k,
        &mut t,
        &mut heat,
    );
    let diffusion = converge(&t, &st.deep, &heat);
    if let Ok(list) = std::env::var("DIAG_CELLS") {
        for i in list.split(',').filter_map(|c| c.parse::<usize>().ok()) {
            let a = grid.area(i) * a2;
            let land: Vec<bool> = grid
                .edges(i)
                .iter()
                .map(|e| setup.land[e.neighbor as usize])
                .collect();
            eprintln!(
                "cell {i}: T {:.1} °C, ice {:.2}, W/m² gyres {:.0}, Ekman {:.0}, diffusion {:.0}, land edges {land:?}, transport {:?}, upwelling {:.2e}",
                st.temperature[i] - 273.15,
                st.ice[i],
                gyres[i] / a,
                (advection[i] - gyres[i]) / a,
                diffusion[i] / a,
                transport[i].map(|x| (x / 1e5).round() / 10.0),
                circulation.upwelling()[i],
            );
            let (rates, sub) = circulation.inflow();
            for (k, e) in grid.edges(i).iter().enumerate() {
                let j = e.neighbor as usize;
                eprintln!(
                    "  edge {k}: neighbor {j} land {} T {:.1} °C, inflow rate {:.2e} 1/s, ekman {:.2} m²/s, sub-steps {sub}",
                    setup.land[j],
                    st.temperature[j] - 273.15,
                    rates[i][k],
                    dot(circulation.ekman()[i], e.normal),
                );
            }
        }
    }
    let lat: Vec<f64> = (0..n).map(|i| grid.lat_lon(i).0.to_degrees()).collect();
    let north = |c: &[f64], edge: f64| -> f64 {
        (0..n).filter(|&i| lat[i] > edge).map(|i| c[i]).sum::<f64>() / 1e15
    };
    if full {
        eprintln!("lat   total  gyres  ekman  diffusion (PW)");
    }
    let mut rows = [[0.0; 4]; 16];
    for (k, edge) in (-70..=80).step_by(10).enumerate() {
        let e = edge as f64;
        let (adv, gyr, dif) = (north(&advection, e), north(&gyres, e), north(&diffusion, e));
        rows[k] = [adv + dif, gyr, adv - gyr, dif];
        if !full {
            continue;
        }
        eprintln!(
            "{edge:4} {:6.2} {:6.2} {:6.2} {:6.2}",
            adv + dif,
            gyr,
            adv - gyr,
            dif
        );
    }
    // The flow of the gyres across 66°N by sector, in Sv, and its heat
    // above the freezing point, in TW.
    for (name, lo, hi) in [
        ("Bering", 150.0f64, 210.0f64),
        ("Fram and Barents", -45.0, 60.0),
        ("Canada", 210.0, 315.0),
    ] {
        let (mut volume, mut warmth) = (0.0, 0.0);
        for i in 0..n {
            if setup.land[i] || lat[i] >= 66.0 {
                continue;
            }
            let lon = grid.lat_lon(i).1.to_degrees().rem_euclid(360.0);
            let (lo, hi) = (lo.rem_euclid(360.0), hi.rem_euclid(360.0));
            let inside = if lo < hi {
                lon >= lo && lon < hi
            } else {
                lon >= lo || lon < hi
            };
            if !inside {
                continue;
            }
            for (k, e) in grid.edges(i).iter().enumerate() {
                let j = e.neighbor as usize;
                if setup.land[j] || lat[j] < 66.0 {
                    continue;
                }
                let f = transport[i][k] * p.current_heat;
                let up = if f > 0.0 { value(i) } else { value(j) };
                volume += f;
                warmth += 1025.0 * 3990.0 * f * (up - p.freezing_k);
            }
        }
        eprintln!(
            "gyres across 66°N, {name}: {:.2} Sv, {:.1} TW",
            volume / 1e6,
            warmth / 1e12
        );
    }
    for (name, edge) in [("north of 66°N", 66.0), ("north of 80°N", 80.0)] {
        let cells: Vec<usize> = (0..n)
            .filter(|&i| lat[i] > edge && !setup.land[i])
            .collect();
        let area: f64 = cells.iter().map(|&i| grid.area(i) * a2).sum();
        let part = |c: &[f64], w: Water| -> f64 {
            cells
                .iter()
                .filter(|&&i| water[i] == w)
                .map(|&i| c[i])
                .sum::<f64>()
                / area
        };
        let frozen = cells.iter().filter(|&&i| water[i] == Water::Frozen).count();
        eprintln!(
            "{name}: {} cells, {frozen} frozen; W/m² open/frozen: gyres {:.1}/{:.1}, Ekman {:.1}/{:.1}, diffusion {:.1}/{:.1}",
            cells.len(),
            part(&gyres, Water::Open),
            part(&gyres, Water::Frozen),
            part(&advection, Water::Open) - part(&gyres, Water::Open),
            part(&advection, Water::Frozen) - part(&gyres, Water::Frozen),
            part(&diffusion, Water::Open),
            part(&diffusion, Water::Frozen),
        );
    }
    rows
}

/// The stress of a year of idealized winds, in N/m², for each month: trade
/// winds from the east and westerlies, which follow the sun by 5° of
/// latitude.
fn seasonal_stress(grid: &Grid, month: usize) -> Vec<Vector> {
    let shift = 5.0 * (2.0 * std::f64::consts::PI * (month as f64 - 3.0) / 12.0).sin();
    (0..grid.len())
        .map(|i| {
            let lat = grid.lat_lon(i).0.to_degrees() - shift;
            let (east, _) = east_north(grid.center(i));
            // -0.07 N/m² at the equator, 0 at 30°, and 0.07 N/m² at 60°.
            scale(east, -0.07 * (3.0 * lat.to_radians()).cos())
        })
        .collect()
}

/// The yearly mean streamfunction of the Earth at face size `n` with the LU
/// factors, and with BiCGSTAB.
fn yearly_mean_streamfunctions(n: usize) -> (Vec<f64>, Vec<f64>) {
    let world = isotherm_import::earth().unwrap();
    let grid = Grid::new(n);
    let setup = Setup::new(&world, &grid, Params::earth());
    let mut direct = isotherm_sim::gyre::Gyres::new(&grid, &setup);
    let mut iterative = isotherm_sim::gyre::Gyres::new(&grid, &setup);
    iterative.use_bicgstab();
    let k = direct.streamfunction().len();
    let (mut a, mut b) = (vec![0.0; k], vec![0.0; k]);
    for month in 0..12 {
        let stress = seasonal_stress(&grid, month);
        direct.solve(&grid, &setup, &stress);
        iterative.solve(&grid, &setup, &stress);
        assert!(iterative.iterations() > 0);
        for (sum, &x) in a.iter_mut().zip(direct.streamfunction()) {
            *sum += x / 12.0;
        }
        for (sum, &x) in b.iter_mut().zip(iterative.streamfunction()) {
            *sum += x / 12.0;
        }
    }
    (a, b)
}

/// The RMS of `a − b` over the RMS of `b`.
fn relative_rms(a: &[f64], b: &[f64]) -> f64 {
    let diff: f64 = a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum();
    let size: f64 = b.iter().map(|y| y * y).sum();
    (diff / size).sqrt()
}

#[test]
fn the_lu_solve_of_the_earth_agrees_with_bicgstab() {
    let (direct, iterative) = yearly_mean_streamfunctions(32);
    let largest = iterative.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    assert!(largest > 1e7, "{largest} m³/s");
    let rms = relative_rms(&direct, &iterative);
    assert!(rms < 0.05, "RMS difference {rms:.2e}");
}

/// [`the_lu_solve_of_the_earth_agrees_with_bicgstab`] on the grid of the
/// gyres of 128, which BiCGSTAB solves in about 8 s a month.
#[test]
#[ignore = "manual: 12 solves of BiCGSTAB at 128"]
fn manual_the_lu_solve_of_the_earth_agrees_with_bicgstab_at_128() {
    let (direct, iterative) = yearly_mean_streamfunctions(64);
    let rms = relative_rms(&direct, &iterative);
    eprintln!("RMS difference {rms:.2e}");
    assert!(rms < 0.05, "RMS difference {rms:.2e}");
}

/// The gyres of a world of sea at face size `n` with one square landmass of
/// `size` degrees on each side of the point at `lat` and `lon` degrees.
fn sea_with_land(n: usize, lat0: f64, lon0: f64, size: f64) -> isotherm_sim::gyre::Gyres {
    let mut world = World::flat("Sea", Planet::earth(), 16);
    world.terrain.sea_level_m = 100.0;
    let grid = Grid::new(n);
    let mut setup = Setup::new(&world, &grid, Params::earth());
    for i in 0..grid.len() {
        let (lat, lon) = grid.lat_lon(i);
        let land = (lat.to_degrees() - lat0).abs() < size && (lon.to_degrees() - lon0).abs() < size;
        setup.land[i] = land;
        setup.sea_depth_m[i] = if land { 0.0 } else { 4000.0 };
    }
    isotherm_sim::gyre::Gyres::new(&grid, &setup)
}

/// The factors of the gyres of worlds of sea with one small landmass at the
/// face size `n` fit the allowance.
fn factors_of_sea_worlds_fit(n: usize) {
    let allowance = isotherm_sim::gyre::factor_bytes(n);
    for (lat, lon, size) in [(0.0, 0.0, 5.0), (0.0, 0.0, 20.0), (45.0, 30.0, 3.0)] {
        let gyres = sea_with_land(n, lat, lon, size);
        let bytes = gyres.factor_heap_bytes().expect("factors");
        assert!(
            bytes <= allowance,
            "{n}, {lat}°: {bytes} of {allowance} bytes"
        );
    }
}

#[test]
fn the_factors_of_a_world_of_sea_fit_the_allowance() {
    factors_of_sea_worlds_fit(32);
}

/// [`the_factors_of_a_world_of_sea_fit_the_allowance`] on the grid of the
/// gyres of 128.
#[test]
#[ignore = "manual: three factorizations at 128"]
fn manual_the_factors_of_a_world_of_sea_fit_the_allowance_at_128() {
    factors_of_sea_worlds_fit(64);
}

#[test]
fn factors_over_the_limit_give_way_to_bicgstab() {
    let world = isotherm_import::earth().unwrap();
    let grid = Grid::new(16);
    let setup = Setup::new(&world, &grid, Params::earth());
    let stress = seasonal_stress(&grid, 0);
    let mut direct = isotherm_sim::gyre::Gyres::new(&grid, &setup);
    assert!(direct.factor_heap_bytes().is_some());
    direct.solve(&grid, &setup, &stress);
    assert_eq!(direct.iterations(), 1);
    let limit = isotherm_sim::gyre::factor_bytes(16) / 10;
    let mut iterative = isotherm_sim::gyre::Gyres::with_factor_limit(&grid, &setup, limit);
    assert!(iterative.factor_heap_bytes().is_none());
    iterative.solve(&grid, &setup, &stress);
    assert!(iterative.iterations() > 1);
    let rms = relative_rms(direct.streamfunction(), iterative.streamfunction());
    assert!(rms < 1e-3, "RMS difference {rms:.2e}");
}
