//! The yearly log of a run, the stop rule, and the detection of a failed
//! run.

use isotherm_sim::progress::{STABLE_K, STABLE_YEARS};
use isotherm_sim::{Model, Params, RunEnd, STEPS_PER_MONTH, STEPS_PER_YEAR, is_stable};
use isotherm_world::{Planet, World};

const FACE: usize = 6;
const YEAR: u64 = STEPS_PER_YEAR as u64;

/// A world of sea, which the model keeps stable for years.
fn world() -> World {
    let mut world = World::flat("Progress", Planet::earth(), 16);
    world.terrain.sea_level_m = 100.0;
    world
}

#[test]
fn each_finished_year_adds_a_summary() {
    let world = world();
    let mut model = Model::new(&world, FACE);
    model.run(YEAR - 1);
    assert!(model.years().is_empty());
    model.run(1);
    assert_eq!(model.years().len(), 1);
    let year = model.years()[0];
    let field = &model.means().last_year().unwrap()[0];
    let grid = model.grid();
    let mean: f64 = (0..grid.len())
        .map(|i| f64::from(field.year[i]) * grid.area(i))
        .sum::<f64>()
        / (4.0 * std::f64::consts::PI);
    assert!((year.mean_c - mean).abs() < 1e-9);
    assert!(
        year.absorbed_w > 150.0 && year.absorbed_w < 350.0,
        "{year:?}"
    );
    assert!(
        year.outgoing_w > 150.0 && year.outgoing_w < 350.0,
        "{year:?}"
    );
}

#[test]
#[ignore = "manual: up to 200 years of the coupled model"]
fn manual_a_run_stops_when_the_yearly_mean_is_stable() {
    let world = world();
    let mut model = Model::new(&world, FACE);
    let limit = 200 * YEAR;
    let steps = model.run(limit);
    assert_eq!(model.end(), Some(RunEnd::Stable));
    assert!(steps < limit);
    assert_eq!(steps, model.step_count());
    assert_eq!(steps % YEAR, 0);
    let means: Vec<f64> = model.years().iter().map(|y| y.mean_c).collect();
    assert!(is_stable(&means));
    assert!(!is_stable(&means[..means.len() - 1]));
    for w in means[means.len() - STABLE_YEARS - 1..].windows(2) {
        assert!((w[1] - w[0]).abs() < STABLE_K);
    }
    // A stable run takes no more steps.
    assert_eq!(model.run(10), 0);
    // A stable run gives off about the light that it absorbs.
    let last = model.years().last().unwrap();
    assert!((last.absorbed_w - last.outgoing_w).abs() < 2.0, "{last:?}");
}

#[test]
fn a_value_that_is_not_finite_fails_the_run_at_the_end_of_the_month() {
    let world = world();
    let params = Params {
        cp: f64::NAN,
        ..Params::earth()
    };
    let mut model = Model::with_params(&world, FACE, params);
    let steps = model.run(YEAR);
    assert_eq!(model.end(), Some(RunEnd::Failed));
    assert_eq!(steps, u64::from(STEPS_PER_MONTH));
}

#[test]
fn a_restored_run_keeps_its_log_and_its_end() {
    let world = world();
    let mut a = Model::new(&world, FACE);
    a.set_settings_key(42);
    a.run(YEAR + 45);
    let state = a.snapshot();
    assert_eq!(state.settings_key, 42);
    assert_eq!(state.years.len(), 1);
    let mut b = Model::restore(&world, state).unwrap();
    assert_eq!(b.settings_key(), 42);
    a.run(YEAR);
    b.run(YEAR);
    assert_eq!(a.years(), b.years());
    assert_eq!(a.snapshot(), b.snapshot());

    let mut failed = a.snapshot();
    failed.end = Some(RunEnd::Failed);
    let mut c = Model::restore(&world, failed).unwrap();
    assert_eq!(c.end(), Some(RunEnd::Failed));
    assert_eq!(c.run(10), 0);
}
