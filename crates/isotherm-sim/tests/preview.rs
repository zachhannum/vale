//! The run with the statistical-dynamical air.

use isotherm_sim::{Model, RunEnd, STEPS_PER_MONTH, STEPS_PER_YEAR};
use isotherm_world::World;

fn earth() -> World {
    isotherm_import::earth().unwrap()
}

#[test]
fn a_year_is_finite_and_sane() {
    let world = earth();
    let mut model = Model::new(&world, 32);
    model.run(u64::from(STEPS_PER_YEAR));
    let t = model.sea_level_temperature_k();
    assert!(t.iter().all(|t| t.is_finite()));
    let mean = model.global_mean(t) - 273.15;
    assert!((5.0..25.0).contains(&mean), "mean {mean} C");
}

#[test]
fn a_saved_run_restores() {
    let world = earth();
    let mut model = Model::new(&world, 16);
    model.run(20);
    let restored = Model::restore(&world, model.snapshot()).unwrap();
    assert_eq!(restored.step_count(), 20);
    assert_eq!(restored.snapshot(), model.snapshot());
}

#[test]
fn a_saved_run_with_the_air_of_another_model_restores_with_a_cold_air() {
    let world = earth();
    let mut model = Model::new(&world, 16);
    model.run(20);
    // The air of the retired primitive-equation core had another length
    // and no tag.
    for air in [Vec::new(), vec![1.0; 5000]] {
        let mut state = model.snapshot();
        state.air = air;
        let mut restored = Model::restore(&world, state).unwrap();
        assert_eq!(restored.step_count(), 20);
        restored.run(10);
        let t = restored.sea_level_temperature_k();
        assert!(t.iter().all(|t| t.is_finite()));
    }
}

#[test]
fn a_snow_that_is_not_finite_on_open_sea_fails_the_run() {
    let world = earth();
    let mut model = Model::new(&world, 16);
    model.run(u64::from(STEPS_PER_YEAR));
    let mut state = model.snapshot();
    // The cell of the GPU test: a cell of open sea near the equator.
    let cell = state.snow_kg.len() / 2;
    assert!(state.ice_m[cell / 4] <= 0.0);
    state.snow_kg[cell] = f64::NAN;
    let mut model = Model::restore(&world, state).unwrap();
    model.run(u64::from(STEPS_PER_MONTH));
    assert_eq!(model.end(), Some(RunEnd::Failed));
    assert_eq!(
        model.failure().as_deref(),
        Some("The snow went out of range.")
    );
}

#[test]
fn a_share_of_ice_that_is_not_finite_fails_the_run() {
    let world = earth();
    let mut model = Model::new(&world, 16);
    model.run(u64::from(STEPS_PER_YEAR));
    let base = model.snapshot();
    let open = base.ice_m.len() / 2;
    let iced = (0..base.ice_m.len())
        .find(|&i| base.ice_m[i] > 0.0)
        .unwrap();
    for cell in [open, iced] {
        let mut state = base.clone();
        state.ice_fraction[cell] = f64::NAN;
        let mut model = Model::restore(&world, state).unwrap();
        model.run(u64::from(STEPS_PER_MONTH));
        assert_eq!(model.end(), Some(RunEnd::Failed), "cell {cell}");
    }
}

#[test]
fn a_value_that_is_not_finite_on_the_floes_fails_the_run() {
    let world = earth();
    let mut model = Model::new(&world, 16);
    model.run(u64::from(STEPS_PER_YEAR));
    let base = model.snapshot();
    let iced: Vec<usize> = (0..base.ice_m.len())
        .filter(|&i| base.ice_m[i] > 0.0)
        .collect();
    let thin = *iced
        .iter()
        .min_by(|&&a, &&b| base.ice_m[a].total_cmp(&base.ice_m[b]))
        .unwrap();
    let thick = *iced
        .iter()
        .max_by(|&&a, &&b| base.ice_m[a].total_cmp(&base.ice_m[b]))
        .unwrap();
    for (cell, field) in [(thin, 0), (thick, 0), (thin, 1), (thick, 1)] {
        let mut state = base.clone();
        if field == 0 {
            state.ice_fraction[cell] = f64::NAN;
        } else {
            state.snow_kg[cell * 4] = f64::NAN;
        }
        let mut model = Model::restore(&world, state).unwrap();
        model.run(u64::from(STEPS_PER_MONTH));
        assert_eq!(
            model.end(),
            Some(RunEnd::Failed),
            "cell {cell}, field {field}"
        );
    }
}

/// A run of 40 years at the smallest grid with these constants stays
/// finite: the solve of the streamfunction keeps the constant mode out of
/// its directions.
#[test]
fn the_streamfunction_of_the_smallest_grid_stays_finite() {
    let world = World::flat("Run", isotherm_world::Planet::earth(), 16);
    let mut params = isotherm_sim::Params::earth();
    params.ocean_capacity *= 1.012;
    params.rain_time_s /= 1.012;
    let mut model = Model::with_params(&world, 4, params);
    model.run(40 * u64::from(STEPS_PER_YEAR));
    assert_ne!(model.end(), Some(RunEnd::Failed), "{:?}", model.failure());
}

#[test]
fn an_empty_band_of_the_vapor_shape_takes_the_mean_of_its_neighbors() {
    use isotherm_sim::preview::vapor_shape;
    let value = |k: usize| 1.0 + (k as f64 * 0.3).sin().abs();
    let mut full = [[0.0f64; 2]; 36];
    for (k, z) in full.iter_mut().enumerate() {
        *z = [value(k), 1.0];
    }
    // Band 20 is the mean of bands 19 and 21. Bands 0 and 1 copy band 2.
    full[20][0] = 0.5 * (value(19) + value(21));
    full[0][0] = value(2);
    full[1][0] = value(2);
    let mut gaps = full;
    for k in [0, 1, 20] {
        gaps[k] = [0.0, 0.0];
    }
    let (a, b) = (vapor_shape(&full, 2.5), vapor_shape(&gaps, 2.5));
    for k in 0..37 {
        assert!(b[k].is_finite());
        assert!(
            (a[k] - b[k]).abs() < 1e-12,
            "node {k}: {} and {}",
            a[k],
            b[k]
        );
    }
}
