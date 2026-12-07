//! The choice between the preview and the core.

use isotherm_sim::{AirKind, Model, Params, STEPS_PER_YEAR};
use isotherm_world::World;

fn earth() -> World {
    isotherm_import::earth().unwrap()
}

#[test]
fn the_kind_follows_the_face_size() {
    assert_eq!(AirKind::for_face_size(8), AirKind::Preview);
    assert_eq!(AirKind::for_face_size(32), AirKind::Preview);
    assert_eq!(AirKind::for_face_size(63), AirKind::Preview);
    assert_eq!(AirKind::for_face_size(64), AirKind::Core);
    assert_eq!(AirKind::for_face_size(128), AirKind::Core);
    assert_eq!(AirKind::for_face_size(256), AirKind::Core);
}

#[test]
fn the_coarse_grid_is_a_preview() {
    let world = earth();
    assert_eq!(Model::new(&world, 32).air_kind(), AirKind::Preview);
}

#[test]
fn an_explicit_core_keeps_the_core_at_a_small_grid() {
    let world = earth();
    let model = Model::with_core(&world, 16, Params::earth(), 8);
    assert_eq!(model.air_kind(), AirKind::Core);
}

#[test]
fn a_preview_year_is_finite_and_sane() {
    let world = earth();
    let mut model = Model::new(&world, 32);
    model.run(u64::from(STEPS_PER_YEAR));
    let t = model.sea_level_temperature_k();
    assert!(t.iter().all(|t| t.is_finite()));
    let mean = model.global_mean(t) - 273.15;
    assert!((5.0..25.0).contains(&mean), "mean {mean} C");
}

#[test]
fn a_saved_preview_restores_as_a_preview() {
    let world = earth();
    let mut model = Model::new(&world, 16);
    model.run(20);
    let state = model.snapshot();
    let restored = Model::restore(&world, state.clone()).unwrap();
    assert_eq!(restored.air_kind(), AirKind::Preview);
    assert_eq!(restored.step_count(), 20);
    assert!(Model::restore_with_core(&world, state, Some(8)).is_err());
}

#[test]
fn a_saved_core_restores_as_a_core() {
    let world = earth();
    let mut model = Model::with_core(&world, 16, Params::earth(), 8);
    model.run(5);
    let state = model.snapshot();
    let restored = Model::restore_with_core(&world, state, Some(8)).unwrap();
    assert_eq!(restored.air_kind(), AirKind::Core);
}
