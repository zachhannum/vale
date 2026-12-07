use isotherm_fields::KEEP_YEARS;
use isotherm_sim::{
    MODEL_VERSION, Model, RunEnd, RunState, STEPS_PER_MONTH, STEPS_PER_YEAR, WaterState,
};
use isotherm_store::{RunFile, WorldFile, load_warm_state, save_warm_state};
use isotherm_world::{Planet, World};
use rusqlite::Connection;

fn world() -> World {
    World::flat("Run", Planet::earth(), 8)
}

/// A model in the second month, with the first month filled.
fn model(world: &World) -> Model {
    let mut model = Model::new(world, 4);
    model.run(u64::from(STEPS_PER_MONTH) + 7);
    model
}

#[test]
fn a_run_round_trips_with_its_partial_month() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    let world = world();
    let mut file = WorldFile::create(&path, &world, "").unwrap();
    assert_eq!(file.load_run().unwrap(), None);
    let state = kept(model(&world).snapshot());
    assert_eq!(state.means.partial().count, 7);
    assert!(state.means.fields()[0].filled[0]);
    file.save_run(&state).unwrap();
    drop(file);
    let (file, _) = WorldFile::open(&path).unwrap();
    assert_eq!(file.load_run().unwrap(), Some(state));
}

#[test]
fn a_run_keeps_its_water_or_its_lack_of_water() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    let world = world();
    let mut file = WorldFile::create(&path, &world, "").unwrap();
    let state = kept(model(&world).snapshot());
    assert!(state.water.fits(6 * 4 * 4));
    assert!(state.water.soil.iter().any(|&w| w > 0.0));
    file.save_run(&state).unwrap();
    assert_eq!(file.load_run().unwrap().unwrap().water, state.water);
    let dry = state.with_water(WaterState::default());
    file.save_run(&dry).unwrap();
    assert_eq!(file.load_run().unwrap(), Some(dry));
}

#[test]
fn a_run_file_writes_the_run_beside_an_open_world_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    let world = world();
    let file = WorldFile::create(&path, &world, "").unwrap();
    let state = kept(model(&world).snapshot());
    RunFile::open(&path).unwrap().save_run(&state).unwrap();
    assert_eq!(file.load_run().unwrap(), Some(state));
}

#[test]
fn a_change_to_the_world_keeps_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    let world = world();
    let mut file = WorldFile::create(&path, &world, "").unwrap();
    let state = kept(model(&world).snapshot());
    file.save_run(&state).unwrap();

    let mut planet = Planet::earth();
    planet.atmosphere.co2_ppm = 560.0;
    file.save_planet(&planet).unwrap();
    assert_eq!(file.load_run().unwrap().as_ref(), Some(&state));
    file.set_sea_level(0.0, 100.0).unwrap();
    assert_eq!(file.load_run().unwrap().as_ref(), Some(&state));
    file.undo().unwrap();
    assert_eq!(file.load_run().unwrap().as_ref(), Some(&state));
    file.redo().unwrap();
    assert_eq!(file.load_run().unwrap().as_ref(), Some(&state));
    file.replace_terrain(&world.terrain, "").unwrap();
    assert_eq!(file.load_run().unwrap().as_ref(), Some(&state));
    file.undo().unwrap();
    assert_eq!(file.load_run().unwrap().as_ref(), Some(&state));

    file.clear_run().unwrap();
    assert_eq!(file.load_run().unwrap(), None);
}

#[test]
fn a_run_of_another_model_version_does_not_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    let world = world();
    let mut file = WorldFile::create(&path, &world, "").unwrap();
    file.save_run(&kept(model(&world).snapshot())).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE isotherm_run SET model_version = ?1",
            [MODEL_VERSION + 1],
        )
        .unwrap();
    assert_eq!(file.load_run().unwrap(), None);
}

#[test]
fn the_run_tables_are_in_the_contents() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    WorldFile::create(&path, &world(), "").unwrap();
    let conn = Connection::open(&path).unwrap();
    let count: i64 = conn
        .query_row(
            "SELECT count(*) FROM gpkg_contents WHERE data_type = 'isotherm'
               AND table_name IN ('isotherm_run', 'isotherm_run_grid', 'isotherm_field',
                 'isotherm_run_year')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 4);
}

#[test]
fn a_run_keeps_its_finished_years_its_log_its_key_and_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    let world = world();
    let mut file = WorldFile::create(&path, &world, "").unwrap();
    let mut model = Model::new(&world, 4);
    model.set_settings_key(u64::MAX - 5);
    let mut state = kept(model.snapshot());
    // Four finished years and ten steps of the fifth, made up: a small
    // coarse run does not keep its air finite for years.
    let cells = isotherm_fields::cells(4);
    let zeros = vec![0.0; cells];
    let values: Vec<&[f64]> = vec![&zeros; isotherm_fields::Output::ALL.len()];
    let mut means = isotherm_fields::Means::new(4, &isotherm_fields::Output::ALL);
    for year in 0..5 {
        let months = if year < 4 { 12 } else { 1 };
        for month in 0..months {
            let steps = if year < 4 { STEPS_PER_MONTH } else { 10 };
            for _ in 0..steps {
                means.add(month, &values);
            }
            if year < 4 {
                means.close();
            }
        }
    }
    state.means = means;
    state.step = 4 * u64::from(STEPS_PER_YEAR) + 10;
    state.years = (0..4)
        .map(|k| isotherm_sim::YearSummary {
            mean_c: 14.0 + f64::from(k),
            absorbed_w: 240.0,
            outgoing_w: 239.0,
        })
        .collect();
    assert_eq!(state.means.finished_years(), KEEP_YEARS);
    assert_eq!(state.years.len(), 4);
    for end in [
        None,
        Some(RunEnd::Stable),
        Some(RunEnd::Failed),
        Some(RunEnd::Unbalanced),
    ] {
        let state = RunState {
            end,
            ..state.clone()
        };
        file.save_run(&state).unwrap();
        let (file, _) = WorldFile::open(&path).unwrap();
        assert_eq!(file.load_run().unwrap(), Some(state));
    }
}

#[test]
fn a_warm_state_round_trips_and_loads_at_any_model_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("earth-4.run");
    assert_eq!(load_warm_state(&path).unwrap(), None);
    let state = kept(model(&world()).snapshot());
    save_warm_state(&path, &state).unwrap();
    assert_eq!(load_warm_state(&path).unwrap().as_ref(), Some(&state));
    let mut later = state.clone();
    later.step += 1;
    save_warm_state(&path, &later).unwrap();
    assert_eq!(load_warm_state(&path).unwrap().as_ref(), Some(&later));

    let conn = Connection::open(&path).unwrap();
    conn.execute(
        "UPDATE isotherm_run SET model_version = ?1",
        [MODEL_VERSION + 1],
    )
    .unwrap();
    assert_eq!(load_warm_state(&path).unwrap(), Some(later));
    conn.execute(
        "UPDATE isotherm_run SET steps_per_year = ?1",
        [STEPS_PER_YEAR + 1],
    )
    .unwrap();
    assert_eq!(load_warm_state(&path).unwrap(), None);
}

/// The state as a file keeps it, with no clear sky.
fn kept(state: RunState) -> RunState {
    RunState {
        clear: Default::default(),
        ..state
    }
}

#[test]
fn a_version_5_file_keeps_its_run_and_takes_an_unbalanced_end() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    let world = world();
    let mut file = WorldFile::create(&path, &world, "").unwrap();
    let state = RunState {
        end: Some(RunEnd::Stable),
        ..kept(model(&world).snapshot())
    };
    file.save_run(&state).unwrap();
    drop(file);
    // The run table of version 5, with no end "unbalanced".
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TABLE old_run (
               id INTEGER PRIMARY KEY CHECK (id = 1),
               face_size INTEGER NOT NULL,
               steps_per_year INTEGER NOT NULL,
               step INTEGER NOT NULL,
               model_version INTEGER NOT NULL,
               partial_month INTEGER NOT NULL,
               partial_count INTEGER NOT NULL,
               settings_key INTEGER NOT NULL,
               ended TEXT CHECK (ended IN ('stable', 'failed')),
               absorbed_sum REAL NOT NULL,
               outgoing_sum REAL NOT NULL);
             INSERT INTO old_run SELECT * FROM isotherm_run;
             DROP TABLE isotherm_run;
             ALTER TABLE old_run RENAME TO isotherm_run;
             UPDATE isotherm_meta SET value = '5' WHERE key = 'format_version';",
        )
        .unwrap();
    let (mut file, _) = WorldFile::open(&path).unwrap();
    assert_eq!(file.load_run().unwrap(), Some(state.clone()));
    let unbalanced = RunState {
        end: Some(RunEnd::Unbalanced),
        ..state
    };
    file.save_run(&unbalanced).unwrap();
    assert_eq!(file.load_run().unwrap(), Some(unbalanced));
}
