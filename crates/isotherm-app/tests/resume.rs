//! A run that the app saves, and that continues when the world opens again.

use isotherm_app::app::{IsothermApp, Layout, Screen};
use isotherm_app::document::Document;
use isotherm_app::headless::harness_with;
use isotherm_fields::{Means, Output};
use isotherm_store::WorldFile;
use isotherm_world::{Planet, World};

fn app(path: &std::path::Path) -> IsothermApp {
    IsothermApp::new(Document::open(path).unwrap(), Layout::Pad)
}

fn steps(app: &IsothermApp) -> u64 {
    app.run
        .borrow()
        .sim
        .as_ref()
        .map_or(0, |sim| sim.step_count())
}

#[test]
fn a_saved_run_continues_when_the_world_opens_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    WorldFile::create(&path, &World::flat("Resume", Planet::earth(), 16), "").unwrap();

    let mut h = harness_with((1194.0, 834.0), app(&path));
    h.state_mut().grid = 8;
    h.state_mut().toggle_run();
    while steps(h.state()) < 400 {
        h.step();
    }
    // The save of the life cycle: the run stays on.
    h.state().save_run().unwrap();
    assert!(h.state().running());
    let saved = h
        .state()
        .run
        .borrow_mut()
        .sim
        .as_mut()
        .unwrap()
        .snapshot()
        .unwrap();
    drop(h);

    let mut h = harness_with((1194.0, 834.0), app(&path));
    let restored = h
        .state()
        .run
        .borrow_mut()
        .sim
        .as_mut()
        .unwrap()
        .snapshot()
        .unwrap();
    // The world file does not keep the clear sky.
    let saved = isotherm_sim::RunState {
        clear: Default::default(),
        ..saved
    };
    assert_eq!(restored, saved);
    assert!(h.state().maps().is_some());
    h.state_mut().toggle_run();
    h.run_steps(2);
    assert!(steps(h.state()) > saved.step);
}

#[test]
fn run_years_saves_the_run_and_gives_the_yearly_means() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    WorldFile::create(&path, &World::flat("Years", Planet::earth(), 16), "").unwrap();
    let mut app = app(&path);
    let text = app.run_years(1, 8).unwrap();
    assert!(text.starts_with("year 1: global mean "), "{text}");
    let (file, _) = WorldFile::open(&path).unwrap();
    let run = file.load_run().unwrap().expect("a saved run");
    assert_eq!(run.step, 360);
    assert_eq!(run.face_size, 8);
}

/// A world file keeps the result of a run at a grid of the retired
/// primitive-equation core. It opens with its result, and a new run uses the
/// simulation grid.
#[test]
fn a_result_of_another_grid_opens_and_a_new_run_uses_the_simulation_grid() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    WorldFile::create(&path, &World::flat("Core", Planet::earth(), 16), "").unwrap();
    {
        // A saved run at 64 with a finished year and the air of the core,
        // which has another length and no tag.
        let world = World::flat("Core", Planet::earth(), 16);
        let mut run = isotherm_sim::Model::new(&world, 64).snapshot();
        let zeros = vec![0.0; isotherm_fields::cells(64)];
        let values: Vec<&[f64]> = vec![&zeros; Output::ALL.len()];
        let mut means = Means::new(64, &Output::ALL);
        for month in 0..12 {
            for _ in 0..isotherm_sim::STEPS_PER_MONTH {
                means.add(month, &values);
            }
            means.close();
        }
        run.means = means;
        run.step = 360;
        run.air = vec![1.0; 5000];
        let (mut file, _) = WorldFile::open(&path).unwrap();
        file.save_run(&run).unwrap();
    }
    let mut h = harness_with((1194.0, 834.0), app(&path));
    assert_eq!(h.state().grid, isotherm_app::memory::SIM_GRID);
    let face = |app: &IsothermApp| app.run.borrow().sim.as_ref().map(|sim| sim.face_size());
    assert_eq!(face(h.state()), Some(64));
    assert_eq!(steps(h.state()), 360);
    assert!(h.state().maps().is_some());
    // The result of another grid has no finishing step.
    assert!(h.state().maps().unwrap().finished.is_none());
    assert!(h.state().stale());
    h.state_mut().toggle_run();
    h.run_steps(2);
    assert_eq!(face(h.state()), Some(32));
    assert!(steps(h.state()) < 360);
}

#[test]
fn the_app_opens_the_last_world_at_its_last_view() {
    use isotherm_app::cli::Args;
    use isotherm_app::globe::WorldView;
    use vale_sphere::{ProjectionKind, ProjectionSpec};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    WorldFile::create(&path, &World::flat("Last", Planet::earth(), 16), "").unwrap();
    let mut first = app(&path);
    first.state_dir = Some(dir.path().to_path_buf());
    first.globe.world_view = WorldView::Flat;
    first.globe.view = vale_globe::view::GlobeView::centered(-40.0, 25.0);
    first.globe.view.zoom = 2.5;
    let spec = ProjectionSpec::new(ProjectionKind::Mercator, 0.0, 0.0);
    first.globe.flat.set_spec(spec);
    first.globe.flat.zoom = 3.0;
    first.remember();
    let view = first.view();

    let next = IsothermApp::from_args(&Args::none(), Some(dir.path())).unwrap();
    assert_eq!(next.doc.path.as_deref(), Some(path.as_path()));
    assert_eq!(next.doc.world.name, "Last");
    assert_eq!(next.screen, Screen::World);
    let got = next.view();
    assert_eq!(got.world_view, WorldView::Flat);
    assert_eq!(got.flat_spec, view.flat_spec);
    assert_eq!(got.flat_zoom, 3.0);
    assert_eq!(got.globe.zoom, 2.5);
    for (a, b) in got
        .globe
        .rot
        .0
        .iter()
        .flatten()
        .zip(view.globe.rot.0.iter().flatten())
    {
        assert!((a - b).abs() < 1e-9);
    }
}

#[test]
fn with_no_last_world_the_app_opens_the_start_screen() {
    use isotherm_app::cli::Args;

    let dir = tempfile::tempdir().unwrap();
    let app = IsothermApp::from_args(&Args::none(), Some(dir.path())).unwrap();
    assert_eq!(app.screen, Screen::Start);
    assert!(app.doc.file.is_none());
    // A world of the last run whose file is gone also opens the start
    // screen.
    let gone = dir.path().join("gone.gpkg");
    let view = app.view();
    isotherm_app::worlds::remember(dir.path(), &gone, view).unwrap();
    let app = IsothermApp::from_args(&Args::none(), Some(dir.path())).unwrap();
    assert_eq!(app.screen, Screen::Start);
}

#[test]
fn the_earth_preset_opens_in_place_of_the_last_world() {
    use clap::Parser;
    use isotherm_app::cli::Args;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    WorldFile::create(&path, &World::flat("Last", Planet::earth(), 16), "").unwrap();
    let mut first = app(&path);
    first.state_dir = Some(dir.path().to_path_buf());
    first.remember();

    let args = Args::parse_from(["isotherm-app", "--preset", "earth"]);
    let app = IsothermApp::from_args(&args, Some(dir.path())).unwrap();
    assert_eq!(app.screen, Screen::World);
    assert_eq!(app.doc.world.name, "Earth");
    assert!(app.doc.file.is_none());
}

/// A world file saved before the finishing step holds the means of the
/// simulation grid only. It opens with the finished values of the quality
/// setting.
#[test]
fn a_run_saved_before_the_finishing_step_opens_with_finished_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    let world = World::flat("Old", Planet::earth(), 16);
    WorldFile::create(&path, &world, "").unwrap();
    {
        let mut run = isotherm_sim::Model::new(&world, 8).snapshot();
        let ones = vec![1.0; isotherm_fields::cells(8)];
        let values: Vec<&[f64]> = vec![&ones; Output::ALL.len()];
        let mut means = Means::new(8, &Output::ALL);
        for month in 0..12 {
            for _ in 0..isotherm_sim::STEPS_PER_MONTH {
                means.add(month, &values);
            }
            means.close();
        }
        run.means = means;
        run.step = 360;
        let (mut file, _) = WorldFile::open(&path).unwrap();
        file.save_run(&run).unwrap();
    }
    let mut app = app(&path);
    app.set_quality(16);
    assert_eq!(app.grid, 8);
    let maps = app.maps().expect("the saved result");
    let finished = maps.finished.as_deref().expect("the finished values");
    assert_eq!(finished.face_size(), Some(16));
    let rain = finished.field(Output::Precipitation).unwrap();
    assert!(rain.year.iter().all(|&p| (p - 1.0).abs() < 1e-4));
}
