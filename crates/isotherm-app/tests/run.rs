//! The run of the open world with no GPU: the states of the capsule, the
//! out-of-date result, the stop rule, and the save.

use isotherm_app::app::{IsothermApp, Layout};
use isotherm_app::document::Document;
use isotherm_app::explore::Layer;
use isotherm_app::run::{CapsuleState, Maps, Phase, Progress};
use isotherm_fields::{KEEP_YEARS, Output, Period};
use isotherm_sim::{RunState, STEPS_PER_YEAR};
use isotherm_store::{RunStatus, WorldFile};
use isotherm_world::{Planet, World};

/// The face size of the runs of the tests.
const FACE: usize = 4;

fn world_file(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("world.gpkg");
    WorldFile::create(&path, &World::flat("Run", Planet::earth(), 16), "").unwrap();
    path
}

fn open(path: &std::path::Path) -> IsothermApp {
    let mut app = IsothermApp::new(Document::open(path).unwrap(), Layout::Pad);
    app.grid = FACE;
    app
}

fn steps(app: &IsothermApp) -> u64 {
    app.run.borrow().sim.as_ref().map_or(0, |s| s.step_count())
}

/// Updates the run until it has done `count` steps or stopped.
fn run_to(app: &mut IsothermApp, count: u64) {
    while steps(app) < count && app.update_run() {}
}

fn snapshot(app: &IsothermApp) -> RunState {
    app.run
        .borrow_mut()
        .sim
        .as_mut()
        .unwrap()
        .snapshot()
        .unwrap()
}

/// Changes the tilt as one undo step.
fn set_tilt(app: &mut IsothermApp, tilt: f64) {
    app.edited();
    let old = app.doc.world.planet.clone();
    app.doc.world.planet.rotation.tilt_deg = tilt;
    app.doc.save_planet(&old).unwrap();
}

/// Changes the CO₂ as one undo step.
fn set_co2(app: &mut IsothermApp, ppm: f64) {
    app.edited();
    let old = app.doc.world.planet.clone();
    app.doc.world.planet.atmosphere.co2_ppm = ppm;
    app.doc.save_planet(&old).unwrap();
}

#[test]
fn the_capsule_shows_each_state_of_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&world_file(dir.path()));
    assert_eq!(app.capsule(), CapsuleState::NoRun);
    assert_eq!(app.capsule().text(), "Run climate");
    app.start_run();
    assert_eq!(app.capsule(), CapsuleState::Preparing);
    assert_eq!(app.capsule().text(), "Preparing…");
    // Five months into year 1.
    run_to(&mut app, u64::from(STEPS_PER_YEAR) + 5 * 30);
    let june = Progress { year: 1, day: 150 };
    assert_eq!(app.capsule(), CapsuleState::Running(june));
    assert_eq!(app.capsule().text(), "Year 1 · June");
    assert_eq!(app.capsule().short_text(), "Year 1 · Jun");
    app.pause();
    assert_eq!(app.capsule(), CapsuleState::Paused(june));
    assert_eq!(app.capsule().text(), "Paused · year 1 · June");
    set_tilt(&mut app, 40.0);
    assert_eq!(app.capsule(), CapsuleState::OutOfDate);
    assert_eq!(app.capsule().text(), "Run");
    app.restart();
    assert_eq!(app.capsule(), CapsuleState::Preparing);
}

#[test]
fn pause_saves_the_run_play_continues_it_and_restart_starts_at_year_0() {
    let dir = tempfile::tempdir().unwrap();
    let path = world_file(dir.path());
    let mut app = open(&path);
    app.start_run();
    run_to(&mut app, 2 * 30);
    app.pause();
    assert_eq!(app.phase(), Phase::Paused);
    let saved = WorldFile::open(&path).unwrap().0.load_run().unwrap();
    assert_eq!(saved.map(|s| s.step), Some(steps(&app)));
    let paused = steps(&app);
    app.update_run();
    assert_eq!(steps(&app), paused);
    app.play();
    run_to(&mut app, paused + 30);
    assert!(steps(&app) > paused);
    app.restart();
    assert_eq!(steps(&app), 0);
    assert_eq!(app.phase(), Phase::Running);
    assert!(app.maps().is_none());
}

#[test]
fn a_change_keeps_the_result_and_marks_it_out_of_date_with_no_question() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&world_file(dir.path()));
    app.start_run();
    run_to(&mut app, u64::from(STEPS_PER_YEAR) + 30);
    assert!(app.running());
    let maps = app.maps().cloned().expect("the maps of year 1");
    set_co2(&mut app, 560.0);
    // The run pauses at the change, and keeps its result.
    assert_eq!(app.phase(), Phase::Paused);
    assert!(app.stale());
    assert_eq!(app.maps(), Some(&maps));
    // Play does not continue a result that is out of date.
    app.play();
    assert_eq!(app.phase(), Phase::Paused);
}

#[test]
fn an_undo_back_to_the_settings_of_the_run_makes_it_current_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&world_file(dir.path()));
    app.start_run();
    run_to(&mut app, 30);
    set_co2(&mut app, 560.0);
    assert!(app.stale());
    app.undo();
    assert!(!app.stale());
    assert_eq!(
        app.capsule(),
        CapsuleState::Paused(Progress { year: 0, day: 30 })
    );
    app.redo();
    assert!(app.stale());
    app.undo();
    app.play();
    assert_eq!(app.phase(), Phase::Running);

    // A new quality only changes the finishing grid, so the run goes on and
    // its result stays current.
    app.set_quality(64);
    assert_eq!(app.phase(), Phase::Running);
    assert!(!app.stale());
}

#[test]
fn a_run_does_not_depend_on_the_order_of_the_edits() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let mut first = open(&world_file(&a));
    set_tilt(&mut first, 35.0);
    set_co2(&mut first, 400.0);
    let mut second = open(&world_file(&b));
    set_co2(&mut second, 400.0);
    set_tilt(&mut second, 35.0);
    for app in [&mut first, &mut second] {
        app.start_run();
        run_to(app, 45);
        app.pause();
    }
    assert_eq!(snapshot(&first), snapshot(&second));
}

#[test]
fn run_after_an_edit_equals_a_new_run_of_the_edited_world() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let mut edited = open(&world_file(&a));
    edited.start_run();
    run_to(&mut edited, 60);
    set_tilt(&mut edited, 10.0);
    edited.start_run();
    run_to(&mut edited, 45);
    edited.pause();

    let mut fresh = open(&world_file(&b));
    set_tilt(&mut fresh, 10.0);
    fresh.start_run();
    run_to(&mut fresh, 45);
    fresh.pause();
    assert_eq!(snapshot(&edited), snapshot(&fresh));
}

#[test]
fn during_a_run_the_maps_are_the_last_finished_year() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&world_file(dir.path()));
    app.start_run();
    run_to(&mut app, u64::from(STEPS_PER_YEAR) - 30);
    assert!(app.maps().is_none());
    run_to(&mut app, u64::from(STEPS_PER_YEAR));
    let year_1 = app.maps().cloned().expect("the maps of year 1");
    let state = snapshot(&app);
    assert_eq!(
        Some(year_1.fields.as_slice()),
        state.means.last_year(),
        "the maps are the last finished year"
    );
    // The maps stay until the next year ends.
    run_to(&mut app, u64::from(STEPS_PER_YEAR) + 5 * 30);
    assert_eq!(app.maps(), Some(&year_1));
    run_to(&mut app, 2 * u64::from(STEPS_PER_YEAR));
    assert_ne!(app.maps(), Some(&year_1));
    let field = app.maps().unwrap().field(Output::Temperature).unwrap();
    assert!(field.get(Period::Month(6)).is_some());
}

/// Runs the world at the coarsest grid until it is stable.
fn stable_app(path: &std::path::Path) -> IsothermApp {
    let mut app = open(path);
    let text = app.run_years(300, FACE).unwrap();
    assert!(text.starts_with("stable at year "), "{text}");
    app
}

#[test]
fn a_run_stops_when_it_is_stable_and_shows_the_mean_of_the_last_years() {
    let dir = tempfile::tempdir().unwrap();
    let path = world_file(dir.path());
    let mut app = stable_app(&path);
    let state = snapshot(&app);
    let year = state.step / u64::from(STEPS_PER_YEAR);
    assert_eq!(app.capsule(), CapsuleState::Stable(year));
    assert_eq!(app.capsule().text(), format!("Stable · year {year}"));
    let means: Vec<f64> = state.years.iter().map(|y| y.mean_c).collect();
    assert!(isotherm_sim::is_stable(&means));
    assert!(!isotherm_sim::is_stable(&means[..means.len() - 1]));
    // A stable run does not go on.
    app.play();
    app.update_run();
    assert_eq!(steps(&app), state.step);
    let mean = state.means.mean_of_years(KEEP_YEARS).unwrap();
    assert_eq!(app.maps().map(|m| m.fields.clone()), Some(mean.clone()));
    assert_eq!(
        Maps::of(&state.means, state.end).map(|m| m.fields),
        Some(mean)
    );
}

#[test]
fn run_years_prints_the_year_where_the_run_is_stable() {
    let dir = tempfile::tempdir().unwrap();
    let path = world_file(dir.path());
    let mut app = open(&path);
    let text = app.run_years(300, FACE).unwrap();
    let year = snapshot(&app).step / u64::from(STEPS_PER_YEAR);
    assert!(year < 300);
    assert!(
        text.starts_with(&format!("stable at year {year}: global mean ")),
        "{text}"
    );
}

#[test]
fn a_run_that_fails_stops_with_run_failed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&world_file(dir.path()));
    app.doc.world.planet.star.luminosity_w = f64::NAN;
    app.start_run();
    run_to(&mut app, u64::from(STEPS_PER_YEAR));
    assert_eq!(app.phase(), Phase::Failed);
    assert_eq!(app.capsule(), CapsuleState::Failed);
    assert_eq!(app.capsule().text(), "Run failed");
    let stopped = steps(&app);
    app.update_run();
    assert_eq!(steps(&app), stopped);
    app.doc.world.planet = Planet::earth();
    app.restart();
    assert_eq!(app.phase(), Phase::Running);
}

#[test]
fn the_world_file_keeps_the_result_and_its_out_of_date_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = world_file(dir.path());
    let mut app = open(&path);
    app.start_run();
    run_to(&mut app, u64::from(STEPS_PER_YEAR) + 30);
    let maps = app.maps().cloned().unwrap();
    set_tilt(&mut app, 50.0);
    app.flush();
    drop(app);
    assert_eq!(
        isotherm_store::summary(&path).unwrap().run,
        RunStatus::OutOfDate
    );

    let mut app = IsothermApp::new(Document::open(&path).unwrap(), Layout::Pad);
    assert_eq!(app.grid, FACE);
    assert_eq!(app.capsule(), CapsuleState::OutOfDate);
    assert_eq!(app.maps(), Some(&maps));
    app.undo();
    assert_eq!(
        app.capsule(),
        CapsuleState::Paused(Progress { year: 1, day: 30 })
    );
    app.flush();
    drop(app);
    assert_eq!(
        isotherm_store::summary(&path).unwrap().run,
        RunStatus::Paused
    );
}

#[test]
fn the_settings_key_of_the_app_is_the_key_of_the_world_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = world_file(dir.path());
    let mut app = open(&path);
    set_tilt(&mut app, 12.0);
    let file = app.doc.file.as_ref().unwrap();
    assert_eq!(app.doc.settings_key(FACE), file.settings_key(FACE).unwrap());
    assert_ne!(app.doc.settings_key(FACE), app.doc.settings_key(8));
}

#[test]
fn a_warm_start_starts_cold_with_no_state_and_then_from_the_saved_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = world_file(dir.path());
    let mut app = open(&path);
    let warm = isotherm_app::warm::path(&dir.path().join("warm"), &app.doc, FACE);
    assert!(warm.starts_with(dir.path().join("warm")));

    let cold = app.run_years_on(300, FACE, None, Some(&warm)).unwrap();
    let lines: Vec<&str> = cold.lines().collect();
    assert!(
        lines[0].starts_with("cold start from the fixed initial state: no warm state at "),
        "{cold}"
    );
    assert!(lines[1].starts_with("stable at year "), "{cold}");
    assert_eq!(
        lines[2],
        format!("saved the warm state to {}", warm.display())
    );
    let cold_end = snapshot(&app);
    let saved = isotherm_store::load_warm_state(&warm).unwrap().unwrap();
    // The warm file does not keep the clear sky.
    let cold_end = isotherm_sim::RunState {
        clear: Default::default(),
        ..cold_end
    };
    assert_eq!(saved, cold_end);

    let mut app = open(&path);
    let text = app.run_years_on(300, FACE, None, Some(&warm)).unwrap();
    assert!(
        text.starts_with(&format!("warm start from {}\n", warm.display())),
        "{text}"
    );
    let warm_end = snapshot(&app);
    let years = |s: &RunState| s.step / u64::from(STEPS_PER_YEAR);
    assert_eq!(warm_end.years.len() as u64, years(&warm_end));
    assert!(years(&warm_end) < years(&cold_end), "{text}\n{cold}");
    assert_eq!(warm_end.end, Some(isotherm_sim::RunEnd::Stable));
}

#[test]
fn a_warm_start_from_the_state_of_another_grid_starts_cold() {
    let dir = tempfile::tempdir().unwrap();
    let path = world_file(dir.path());
    let mut app = open(&path);
    let warm = dir.path().join("warm.run");
    app.run_years_on(1, FACE, None, Some(&warm)).unwrap();
    let text = app.run_years_on(1, 2 * FACE, None, Some(&warm)).unwrap();
    let first = text.lines().next().unwrap();
    assert!(
        first.starts_with("cold start from the fixed initial state: ")
            && first.ends_with("is of another grid"),
        "{text}"
    );
    assert!(text.ends_with(", not stable"), "{text}");
}

#[test]
fn the_finishing_step_gives_the_temperature_the_rain_and_the_snow_on_its_grid() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&world_file(dir.path()));
    app.set_quality(16);
    app.start_run();
    run_to(&mut app, u64::from(STEPS_PER_YEAR));
    let maps = app.maps().expect("the maps of a year");
    let finished = maps.finished.as_deref().expect("the finished maps");
    assert_eq!(finished.face_size(), Some(16));
    for output in [Output::Temperature, Output::Precipitation, Output::Snowfall] {
        let field = finished.field(output).expect("a finished output");
        assert!(field.get(Period::Year).is_some(), "{output:?}");
    }
    // The layers of the temperature and the rain read the finished maps,
    // and the others read the maps of the run.
    for layer in [
        Layer::Temperature,
        Layer::Precipitation,
        Layer::Snow,
        Layer::ClimateClass,
    ] {
        assert_eq!(
            app.layer_maps(layer).unwrap().face_size(),
            Some(16),
            "{layer:?}"
        );
    }
    assert_eq!(
        app.layer_maps(Layer::Humidity).unwrap().face_size(),
        Some(FACE)
    );
    // At the grid of the run, there is no finishing step.
    app.set_quality(FACE);
    assert!(app.maps().unwrap().finished.is_none());
}

/// In a window, a thread builds the tables of the finishing step, and a
/// new run keeps the tables of the quality that did not change.
#[test]
fn a_thread_builds_the_tables_of_the_finishing_step_and_a_new_run_keeps_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = open(&world_file(dir.path()));
    app.start_run();
    run_to(&mut app, u64::from(STEPS_PER_YEAR));
    app.set_threaded();
    app.set_quality(8);
    assert!(
        app.finishing().is_none(),
        "the tables wait for their thread"
    );
    // While the new tables build, the maps keep finished values.
    app.update_run();
    let kept = app.maps().and_then(|m| m.finished.as_deref());
    assert!(kept.is_some(), "the maps keep finished values");
    let start = std::time::Instant::now();
    let finished = |app: &IsothermApp| {
        (app.maps().and_then(|m| m.finished.as_deref())).is_some_and(|f| f.face_size() == Some(8))
    };
    while !finished(&app) {
        app.update_run();
        assert!(start.elapsed().as_secs() < 60, "no finished maps");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let tables = app.finishing().expect("the built tables");
    app.start_run();
    let again = app.finishing().expect("the same tables");
    assert!(std::sync::Arc::ptr_eq(&tables, &again));
}

/// The quality setting is saved in the world file, and the world opens
/// at it.
#[test]
fn the_world_opens_at_its_saved_quality() {
    let dir = tempfile::tempdir().unwrap();
    let path = world_file(dir.path());
    let mut app = open(&path);
    let Some(&other) = app.qualities.iter().find(|&&q| q != app.quality) else {
        // The device offers one quality only.
        return;
    };
    app.set_quality(other);
    drop(app);
    assert_eq!(open(&path).quality, other);
}

/// The share of the cells of the simulation grid, over the 12 months,
/// whose mean finished rain at Fine is within 25 % of their rain, for the
/// saved run of the world file `ISOTHERM_SHARE_WORLD`.
#[test]
#[ignore = "manual"]
fn manual_share_of_the_cells_within_25_percent() {
    let Ok(path) = std::env::var("ISOTHERM_SHARE_WORLD") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("world.gpkg");
    std::fs::copy(&path, &copy).unwrap();
    let mut app = IsothermApp::new(Document::open(&copy).unwrap(), Layout::Pad);
    app.use_quality(128);
    let maps = app.maps().expect("a saved run");
    let finished = maps.finished.as_deref().expect("finished maps");
    let grid = isotherm_sim::Grid::new(maps.face_size().unwrap());
    let world = &app.doc.world;
    let constants = isotherm_finish::Constants::new(world, &isotherm_sim::Params::earth());
    let size = finished.face_size().unwrap();
    let finisher = isotherm_finish::Finisher::new(world, &grid, size, constants);
    let coarse = maps.field(Output::Precipitation).unwrap();
    let fine = finished.field(Output::Precipitation).unwrap();
    let (mut all, mut all_in, mut wet, mut wet_in) = (0usize, 0usize, 0usize, 0usize);
    for m in 0..12 {
        let mut sums = vec![(0.0f64, 0.0f64); grid.len()];
        for (i, &v) in fine.months[m].iter().enumerate() {
            let a = f64::from(finisher.areas()[i]);
            let s = &mut sums[finisher.parent(i)];
            s.0 += a * f64::from(v);
            s.1 += a;
        }
        for (c, &(rain, area)) in sums.iter().enumerate() {
            let pc = f64::from(coarse.months[m][c]).max(0.0);
            let within = (rain / area - pc).abs() <= 0.25 * pc + 1e-6;
            all += 1;
            all_in += usize::from(within);
            if pc > 0.5 {
                wet += 1;
                wet_in += usize::from(within);
            }
        }
    }
    println!(
        "SHARE {size}: {:.1} % of all cells, {:.1} % of the cells above 0.5 mm/day",
        100.0 * all_in as f64 / all as f64,
        100.0 * wet_in as f64 / wet as f64
    );
}

/// The July rain of the cells at the edges between two equatorial faces,
/// at 20 to 25° S, against the value that a quadratic in latitude and
/// longitude, fitted to the cells around, gives at the cell, for the saved
/// run of the world file `ISOTHERM_SEAM_WORLD`. The cells inside the faces
/// in the same band give the same measure for comparison. With
/// `ISOTHERM_SEAM_OUTPUT`, the measure takes another output.
#[test]
#[ignore = "manual"]
fn manual_rain_of_the_cells_at_the_face_edges() {
    let Ok(path) = std::env::var("ISOTHERM_SEAM_WORLD") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("world.gpkg");
    std::fs::copy(&path, &copy).unwrap();
    let app = IsothermApp::new(Document::open(&copy).unwrap(), Layout::Pad);
    let maps = app.maps().expect("a saved run");
    let grid = isotherm_sim::Grid::new(maps.face_size().unwrap());
    let output = match std::env::var("ISOTHERM_SEAM_OUTPUT").as_deref() {
        Ok("temperature") => Output::Temperature,
        Ok("humidity") => Output::Humidity,
        Ok("cloud") => Output::CloudCover,
        Ok("east") => Output::WindEast,
        Ok("north") => Output::WindNorth,
        _ => Output::Precipitation,
    };
    let field = &maps.field(output).unwrap().months[6];
    let value = |i: usize| f64::from(field[i]);
    let n = grid.n();
    let (mut seam, mut inside) = (Vec::new(), Vec::new());
    for i in 0..grid.len() {
        let (face, x, y) = grid.face_xy(i);
        let (lat, lon) = grid.lat_lon(i);
        if face >= 4 || !(-25.0..=-20.0).contains(&lat.to_degrees()) {
            continue;
        }
        // The cells within two cells along the grid lines, through the
        // edges of the neighbors.
        let mut around = vec![i];
        for _ in 0..2 {
            let now = around.clone();
            for &c in &now {
                for e in grid.edges(c) {
                    let j = e.neighbor as usize;
                    if !around.contains(&j) {
                        around.push(j);
                    }
                }
            }
        }
        around.remove(0);
        // Fit a + b dlon + c dlat + d dlon² + e dlon dlat + f dlat².
        let mut m = [[0.0f64; 6]; 6];
        let mut r = [0.0f64; 6];
        for &j in &around {
            let (la, lo) = grid.lat_lon(j);
            let mut dlon = lo - lon;
            if dlon > std::f64::consts::PI {
                dlon -= std::f64::consts::TAU;
            } else if dlon < -std::f64::consts::PI {
                dlon += std::f64::consts::TAU;
            }
            let (u, v) = (dlon * lat.cos(), la - lat);
            let row = [1.0, u, v, u * u, u * v, v * v];
            for a in 0..6 {
                r[a] += row[a] * value(j);
                for b in 0..6 {
                    m[a][b] += row[a] * row[b];
                }
            }
        }
        for col in 0..6 {
            let p = (col..6)
                .max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))
                .unwrap();
            m.swap(col, p);
            r.swap(col, p);
            for row in 0..6 {
                if row != col {
                    let f = m[row][col] / m[col][col];
                    let pivot = m[col];
                    for (x, p) in m[row].iter_mut().zip(pivot) {
                        *x -= f * p;
                    }
                    r[row] -= f * r[col];
                }
            }
        }
        let fit = r[0] / m[0][0];
        // Dry cells give large shares of small differences.
        if output == Output::Precipitation && fit < 0.5 {
            continue;
        }
        let diff = (value(i) - fit) / fit.abs().max(1e-6);
        let at_seam = x == 0 || x == n - 1 || y == 0 || y == n - 1;
        if at_seam {
            println!(
                "SEAM lon {:7.2} lat {:6.2} value {:7.3} fit {fit:7.3} diff {:+6.1} %",
                lon.to_degrees(),
                lat.to_degrees(),
                value(i),
                100.0 * diff
            );
            seam.push(diff.abs());
        } else {
            inside.push(diff.abs());
        }
    }
    let stats = |v: &[f64]| {
        let max = v.iter().copied().fold(0.0, f64::max);
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        format!(
            "max {:.1} %, mean {:.1} %, {} cells",
            100.0 * max,
            100.0 * mean,
            v.len()
        )
    };
    println!("SEAM cells: {}", stats(&seam));
    println!("INSIDE cells: {}", stats(&inside));
}
