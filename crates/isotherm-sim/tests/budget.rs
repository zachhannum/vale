//! The energy and the water of a model step, and the nesting of the blocks.

use isotherm_sim::{Grid, Model, Params};
use isotherm_world::{Heightmap, Planet, World};

const N: usize = 8;

/// A world with a continent over the half of the sphere east of the
/// meridian 0° and between 50° south and 70° north, with a plateau of 3,000 m,
/// in a sea 3,000 m deep.
fn continent() -> World {
    let fine = 2 * N;
    let mut world = World::flat("Continent", Planet::earth(), fine);
    let mut map = Heightmap::new(fine, world.terrain.level(-3000.0));
    let grid = Grid::new(fine);
    for i in 0..grid.len() {
        let (lat, lon) = grid.lat_lon(i);
        let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
        if lon > 0.0 && lat > -50.0 && lat < 70.0 {
            let (face, x, y) = grid.face_xy(i);
            let z = if (60.0..120.0).contains(&lon) && lat > 20.0 && lat < 45.0 {
                3000.0
            } else {
                300.0
            };
            map.set(face, x, y, world.terrain.level(z));
        }
    }
    world.terrain.heights = map;
    world
}

/// The energy and the water that the steps of `model` leave unexplained, as
/// a share of the flows of each step: the worst of each.
fn worst_closure(model: &mut Model, steps: usize) -> (f64, f64) {
    let mut last = model.budget();
    let (mut energy, mut water): (f64, f64) = (0.0, 0.0);
    for _ in 0..steps {
        model.step();
        let b = model.budget();
        let de = b.energy
            - last.energy
            - (b.energy_in - last.energy_in)
            - (b.energy_transport - last.energy_transport);
        let dw = b.water - last.water + (b.water_out - last.water_out);
        energy = energy.max((de / (b.energy_gross - last.energy_gross)).abs());
        water = water.max((dw / (b.water_gross - last.water_gross)).abs());
        last = b;
    }
    (energy, water)
}

#[test]
fn the_energy_and_the_water_close_each_step_over_land_sea_and_ice() {
    // The run starts in the northern autumn, so the polar sea freezes and
    // the snow falls and melts in the steps of the test.
    let world = continent();
    let mut model = Model::new_core(&world, N);
    model.run(3);
    let mut state = model.snapshot();
    state.step = 240;
    let mut model = Model::restore(&world, state).unwrap();
    let (energy, water) = worst_closure(&mut model, 60);
    println!("energy {energy:.2e}, water {water:.2e} of the flows of a step");
    assert!(energy < 1e-10, "energy {energy:e}");
    assert!(water < 1e-10, "water {water:e}");
    // The run had sea ice and snow.
    assert!(model.ice_m().iter().any(|&h| h > 0.0));
    assert!(model.snow_kg().iter().any(|&s| s > 0.0));
}

#[test]
fn a_world_of_land_closes_its_budget() {
    let mut world = World::flat("Land", Planet::earth(), 16);
    let level = world.terrain.level(500.0);
    world.terrain.heights = Heightmap::new(16, level);
    let mut model = Model::new_core(&world, N);
    let (energy, water) = worst_closure(&mut model, 20);
    println!("energy {energy:.2e}, water {water:.2e}");
    assert!(energy < 1e-10 && water < 1e-10, "{energy:e} {water:e}");
}

#[test]
fn the_carry_stays_small_against_the_flows() {
    let mut model = Model::new_core(&continent(), N);
    model.run(10);
    let blocks = model.blocks();
    let carry: f64 = (0..blocks.cells())
        .map(|c| blocks.carry_e[c].abs())
        .sum::<f64>()
        / blocks.cells() as f64;
    let rms = (0..blocks.cells())
        .map(|c| blocks.carry_e[c].powi(2))
        .sum::<f64>()
        .sqrt()
        / (blocks.cells() as f64).sqrt();
    println!(
        "carry: mean |ΔE| {carry:.3e} J/m², RMS {rms:.3e} J/m² ({:.1} W/m²)",
        rms / model.dt_s()
    );
    // J/m² of a day, against about 4e7 J/m² of the flows of a day.
    assert!(carry < 1e7, "{carry} J/m²");
    assert!(carry > 0.0);
}

#[test]
fn snow_over_its_cap_runs_off_and_the_budget_closes() {
    // A small cap makes the snow of the cold land spill in the steps of the
    // test.
    let world = continent();
    let mut params = Params::earth();
    params.max_snow_kg = 0.5;
    let mut model = Model::with_core(&world, N, params, isotherm_sim::atmos::default_core(N));
    let (energy, water) = worst_closure(&mut model, 60);
    println!("energy {energy:.2e}, water {water:.2e}");
    assert!(model.snow_kg().iter().any(|&s| s >= 0.5 - 1e-12));
    assert!(energy < 1e-10 && water < 1e-10, "{energy:e} {water:e}");
}
