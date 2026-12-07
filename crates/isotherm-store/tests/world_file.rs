use std::path::{Path, PathBuf};

use isotherm_sim::RunEnd;
use isotherm_store::{
    FORMAT_VERSION, Restored, RunStatus, StoreError, Summary, Thumbnail, WorldFile, summary,
};
use isotherm_world::{Heightmap, Humidity, Moon, Planet, Terrain, World};
use rusqlite::Connection;

const TILE: usize = 4;

fn path(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("world.gpkg")
}

fn planet() -> Planet {
    let mut planet = Planet::earth();
    planet.radius_m = 3_000_000.0;
    planet.atmosphere.co2_ppm = 900.0;
    planet.moons = vec![
        Moon {
            mass_kg: 1.0e22,
            distance_m: 2.0e8,
        },
        Moon {
            mass_kg: 3.0e21,
            distance_m: 5.0e8,
        },
    ];
    planet
}

/// A terrain of 10 texels on each side of a face, with tiles of 4 texels,
/// and texels that differ on three tiles.
fn terrain(seed: u16, low_m: f64, high_m: f64) -> Terrain {
    let mut heights = Heightmap::with_tile_size(10, TILE, 1000 + seed);
    let texels = |k: u16| -> Vec<u16> {
        (0..TILE * TILE)
            .map(|i| seed.wrapping_mul(97).wrapping_add(k * 300 + i as u16 * 7))
            .collect()
    };
    heights.load_tile(0, 0, 0, &texels(1));
    heights.load_tile(3, 2, 1, &texels(2));
    heights.load_tile(5, 1, 2, &texels(3));
    let mut terrain = Terrain::new(heights, low_m, high_m);
    terrain.sea_level_m = -100.0 + f64::from(seed);
    terrain
}

fn world() -> World {
    World {
        name: "Tethys".to_owned(),
        planet: planet(),
        terrain: terrain(1, -6000.0, 9000.0),
    }
}

fn tiles(terrain: &Terrain) -> Vec<((usize, usize, usize), Vec<u16>)> {
    let h = &terrain.heights;
    h.allocated()
        .map(|i| (h.tile_key(i), h.tile(i).unwrap().to_vec()))
        .collect()
}

fn assert_same_terrain(a: &Terrain, b: &Terrain) {
    assert_eq!(a.heights.face_size(), b.heights.face_size());
    assert_eq!(a.heights.tile_size(), b.heights.tile_size());
    assert_eq!(a.heights.base(), b.heights.base());
    assert_eq!((a.low_m, a.high_m), (b.low_m, b.high_m));
    assert_eq!(a.sea_level_m, b.sea_level_m);
    assert_eq!(tiles(a), tiles(b));
}

fn reopen(path: &Path) -> (WorldFile, World) {
    WorldFile::open(path).unwrap()
}

#[test]
fn a_world_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let original = world();
    WorldFile::create(path(&dir), &original, "").unwrap();
    let (file, opened) = reopen(&path(&dir));
    assert_eq!(opened.name, "Tethys");
    assert_eq!(opened.planet, original.planet);
    assert_eq!(opened.planet.moons.len(), 2);
    assert_same_terrain(&opened.terrain, &original.terrain);
    assert_eq!(tiles(&opened.terrain).len(), 3);
    assert!(!file.can_undo() && !file.can_redo());
}

#[test]
fn the_quality_round_trips_with_no_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = WorldFile::create(path(&dir), &world(), "").unwrap();
    assert_eq!(file.quality().unwrap(), None);
    file.set_quality(256).unwrap();
    drop(file);
    let (file, _) = reopen(&path(&dir));
    assert_eq!(file.quality().unwrap(), Some(256));
    assert!(!file.can_undo());
}

#[test]
fn create_refuses_a_path_that_exists() {
    let dir = tempfile::tempdir().unwrap();
    WorldFile::create(path(&dir), &world(), "").unwrap();
    assert!(matches!(
        WorldFile::create(path(&dir), &world(), ""),
        Err(StoreError::Io(_))
    ));
}

#[test]
fn sea_level_undo_and_redo_also_after_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = WorldFile::create(path(&dir), &world(), "").unwrap();
    file.set_sea_level(-99.0, 250.0).unwrap();
    file.set_sea_level(250.0, 400.0).unwrap();
    drop(file);

    let (mut file, opened) = reopen(&path(&dir));
    assert_eq!(opened.terrain.sea_level_m, 400.0);
    assert!(file.can_undo() && !file.can_redo());
    assert!(matches!(file.undo().unwrap(), Some(Restored::SeaLevel(m)) if m == 250.0));
    drop(file);

    let (mut file, opened) = reopen(&path(&dir));
    assert_eq!(opened.terrain.sea_level_m, 250.0);
    assert!(file.can_undo() && file.can_redo());
    assert!(matches!(file.undo().unwrap(), Some(Restored::SeaLevel(m)) if m == -99.0));
    assert!(!file.can_undo());
    assert!(file.undo().unwrap().is_none());
    drop(file);

    let (mut file, opened) = reopen(&path(&dir));
    assert_eq!(opened.terrain.sea_level_m, -99.0);
    assert!(matches!(file.redo().unwrap(), Some(Restored::SeaLevel(m)) if m == 250.0));
    assert!(matches!(file.redo().unwrap(), Some(Restored::SeaLevel(m)) if m == 400.0));
    assert!(file.redo().unwrap().is_none());
    drop(file);
    assert_eq!(reopen(&path(&dir)).1.terrain.sea_level_m, 400.0);
}

#[test]
fn a_new_step_drops_the_redo_steps() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = WorldFile::create(path(&dir), &world(), "").unwrap();
    file.set_sea_level(-99.0, 10.0).unwrap();
    file.undo().unwrap();
    assert!(file.can_redo());
    file.set_sea_level(-99.0, 20.0).unwrap();
    assert!(!file.can_redo());
    assert!(matches!(file.undo().unwrap(), Some(Restored::SeaLevel(m)) if m == -99.0));
    assert!(!file.can_undo());
}

#[test]
fn replace_terrain_then_undo_restores_the_old_tiles_and_range() {
    let dir = tempfile::tempdir().unwrap();
    let original = world();
    let mut file = WorldFile::create(path(&dir), &original, "").unwrap();
    let new = terrain(7, 100.0, 4100.0);
    file.replace_terrain(&new, "").unwrap();
    drop(file);

    let (mut file, opened) = reopen(&path(&dir));
    assert_same_terrain(&opened.terrain, &new);
    let Some(Restored::Terrain(old)) = file.undo().unwrap() else {
        panic!("a terrain");
    };
    assert_same_terrain(&old, &original.terrain);
    drop(file);

    let (mut file, opened) = reopen(&path(&dir));
    assert_same_terrain(&opened.terrain, &original.terrain);
    let Some(Restored::Terrain(again)) = file.redo().unwrap() else {
        panic!("a terrain");
    };
    assert_same_terrain(&again, &new);
    drop(file);
    assert_same_terrain(&reopen(&path(&dir)).1.terrain, &new);
}

#[test]
fn save_planet_then_undo() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = WorldFile::create(path(&dir), &world(), "").unwrap();
    file.save_planet(&Planet::earth()).unwrap();
    assert_eq!(reopen(&path(&dir)).1.planet, Planet::earth());
    let Some(Restored::Planet(old)) = file.undo().unwrap() else {
        panic!("a planet");
    };
    assert_eq!(old, planet());
    assert_eq!(reopen(&path(&dir)).1.planet, planet());
    let Some(Restored::Planet(new)) = file.redo().unwrap() else {
        panic!("a planet");
    };
    assert_eq!(new, Planet::earth());
}

#[test]
fn the_humidity_round_trips_with_undo() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = WorldFile::create(path(&dir), &world(), "").unwrap();
    for humidity in [Humidity::Drier, Humidity::Wetter, Humidity::EarthLike] {
        let mut wet = planet();
        wet.atmosphere.humidity = humidity;
        file.save_planet(&wet).unwrap();
        assert_eq!(reopen(&path(&dir)).1.planet, wet);
    }
    let Some(Restored::Planet(old)) = file.undo().unwrap() else {
        panic!("a planet");
    };
    assert_eq!(old.atmosphere.humidity, Humidity::Wetter);
}

#[test]
fn a_version_4_file_opens_with_the_earth_like_humidity() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = WorldFile::create(path(&dir), &world(), "").unwrap();
    let mut dry = planet();
    dry.atmosphere.humidity = Humidity::Drier;
    file.save_planet(&dry).unwrap();
    drop(file);
    make_v4(&path(&dir));

    let (mut file, opened) = reopen(&path(&dir));
    assert_eq!(opened.planet, planet());
    assert_eq!(file_version(&path(&dir)), FORMAT_VERSION.to_string());
    let Some(Restored::Planet(old)) = file.undo().unwrap() else {
        panic!("a planet");
    };
    assert_eq!(old, planet());
}

#[test]
fn the_undo_log_keeps_at_most_the_step_limit() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = WorldFile::create(path(&dir), &world(), "").unwrap();
    for i in 0..isotherm_store::UNDO_STEPS + 5 {
        file.set_sea_level(i as f64, i as f64 + 1.0).unwrap();
    }
    let mut undone = 0;
    while file.undo().unwrap().is_some() {
        undone += 1;
    }
    assert_eq!(undone, isotherm_store::UNDO_STEPS);
}

#[test]
fn a_newer_format_version_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    WorldFile::create(path(&dir), &world(), "").unwrap();
    let conn = Connection::open(path(&dir)).unwrap();
    conn.execute(
        "UPDATE isotherm_meta SET value = ?1 WHERE key = 'format_version'",
        [(FORMAT_VERSION + 1).to_string()],
    )
    .unwrap();
    drop(conn);
    match WorldFile::open(path(&dir)) {
        Err(StoreError::NewerFormat { file, app }) => {
            assert_eq!((file, app), (FORMAT_VERSION + 1, FORMAT_VERSION));
        }
        _ => panic!("the newer file opened"),
    }
}

#[test]
fn a_new_file_has_the_current_format_version() {
    let dir = tempfile::tempdir().unwrap();
    WorldFile::create(path(&dir), &world(), "").unwrap();
    let conn = Connection::open(path(&dir)).unwrap();
    let version: String = conn
        .query_row(
            "SELECT value FROM isotherm_meta WHERE key = 'format_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(version, FORMAT_VERSION.to_string());
    drop(conn);
    assert_eq!(reopen(&path(&dir)).1.name, "Tethys");
}

#[test]
fn a_file_that_is_not_a_world_is_refused() {
    let dir = tempfile::tempdir().unwrap();

    let plain = dir.path().join("plain.sqlite");
    Connection::open(&plain)
        .unwrap()
        .execute_batch("CREATE TABLE t (x INTEGER)")
        .unwrap();
    assert!(matches!(
        WorldFile::open(&plain),
        Err(StoreError::NotAWorld)
    ));

    let vale = dir.path().join("vale.gpkg");
    Connection::open(&vale)
        .unwrap()
        .execute_batch(
            "PRAGMA application_id = 1196444487;
             CREATE TABLE vale_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO vale_meta VALUES ('format_version', '43');",
        )
        .unwrap();
    assert!(matches!(WorldFile::open(&vale), Err(StoreError::NotAWorld)));

    let text = dir.path().join("text.gpkg");
    std::fs::write(
        &text,
        "not a database, but long enough to be read as a header ".repeat(4),
    )
    .unwrap();
    assert!(matches!(WorldFile::open(&text), Err(StoreError::NotAWorld)));
}

#[test]
fn the_file_is_a_geopackage() {
    let dir = tempfile::tempdir().unwrap();
    WorldFile::create(path(&dir), &world(), "").unwrap();
    let conn = Connection::open(path(&dir)).unwrap();
    let id: i64 = conn
        .query_row("PRAGMA application_id", [], |r| r.get(0))
        .unwrap();
    assert_eq!(id, 0x4750_4B47);
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 10300);
    let listed: i64 = conn
        .query_row(
            "SELECT count(*) FROM gpkg_contents
             WHERE data_type = 'isotherm' AND table_name GLOB 'isotherm_*'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let tables: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name GLOB 'isotherm_*'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(listed, tables);
    let ok: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ok, "ok");
}

fn thumbnail() -> Thumbnail {
    let (width, height) = (5, 3);
    Thumbnail {
        width,
        height,
        rgba: (0..width * height * 4).map(|i| (i * 13) as u8).collect(),
    }
}

/// Makes the world file at `path` a file of format version 4, as the app
/// of that version wrote it, with no humidity.
fn make_v4(path: &Path) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(
        "ALTER TABLE isotherm_planet DROP COLUMN humidity;
         UPDATE isotherm_meta SET value = '4' WHERE key = 'format_version';",
    )
    .unwrap();
    let blobs: Vec<(i64, Vec<u8>)> = conn
        .prepare("SELECT id, planet FROM isotherm_undo WHERE planet IS NOT NULL")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    for (id, mut blob) in blobs {
        // The humidity is the 14th number.
        blob.drain(13 * 8..14 * 8);
        conn.execute(
            "UPDATE isotherm_undo SET planet = ?1 WHERE id = ?2",
            rusqlite::params![blob, id],
        )
        .unwrap();
    }
}

/// Makes the world file at `path` a file of format version 3, as the app
/// of that version wrote it, with no run.
fn make_v3(path: &Path) {
    make_v4(path);
    Connection::open(path)
        .unwrap()
        .execute_batch(
            "DROP TABLE isotherm_run;
             DROP TABLE isotherm_run_grid;
             DROP TABLE isotherm_field;
             DROP TABLE isotherm_run_year;
             DELETE FROM gpkg_contents WHERE table_name = 'isotherm_run_year';
             DELETE FROM gpkg_extensions WHERE table_name = 'isotherm_run_year';
             CREATE TABLE isotherm_run (
               id INTEGER PRIMARY KEY CHECK (id = 1),
               face_size INTEGER NOT NULL,
               steps_per_year INTEGER NOT NULL,
               step INTEGER NOT NULL,
               model_version INTEGER NOT NULL,
               partial_month INTEGER NOT NULL,
               partial_count INTEGER NOT NULL);
             CREATE TABLE isotherm_run_grid (
               name TEXT PRIMARY KEY,
               data BLOB NOT NULL);
             CREATE TABLE isotherm_field (
               output TEXT NOT NULL,
               period INTEGER NOT NULL CHECK (period BETWEEN 0 AND 11),
               data BLOB NOT NULL,
               PRIMARY KEY (output, period));
             ALTER TABLE isotherm_terrain DROP COLUMN revision;
             ALTER TABLE isotherm_terrain DROP COLUMN source;
             ALTER TABLE isotherm_undo_terrain DROP COLUMN revision;
             ALTER TABLE isotherm_undo_terrain DROP COLUMN source;
             DELETE FROM isotherm_meta WHERE key = 'terrain_revision_next';
             UPDATE isotherm_meta SET value = '3' WHERE key = 'format_version';",
        )
        .unwrap();
}

/// Makes the world file at `path` a file of format version 2, as the app
/// of that version wrote it.
fn make_v2(path: &Path) {
    make_v3(path);
    Connection::open(path)
        .unwrap()
        .execute_batch(
            "DROP TABLE isotherm_thumbnail;
             DELETE FROM gpkg_contents WHERE table_name = 'isotherm_thumbnail';
             DELETE FROM gpkg_extensions WHERE table_name = 'isotherm_thumbnail';
             UPDATE isotherm_meta SET value = '2' WHERE key = 'format_version';",
        )
        .unwrap();
}

fn file_version(path: &Path) -> String {
    Connection::open(path)
        .unwrap()
        .query_row(
            "SELECT value FROM isotherm_meta WHERE key = 'format_version'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn a_version_2_file_opens_with_the_world_and_no_thumbnail() {
    let dir = tempfile::tempdir().unwrap();
    let original = world();
    let mut file = WorldFile::create(path(&dir), &original, "").unwrap();
    file.set_sea_level(-99.0, 250.0).unwrap();
    drop(file);
    make_v2(&path(&dir));

    let (mut file, opened) = reopen(&path(&dir));
    assert_eq!(opened.name, "Tethys");
    assert_eq!(opened.planet, original.planet);
    assert_eq!(opened.terrain.sea_level_m, 250.0);
    assert!(file.can_undo());
    assert_eq!(file_version(&path(&dir)), FORMAT_VERSION.to_string());
    assert_eq!(summary(path(&dir)).unwrap().thumbnail, None);

    file.set_thumbnail(&thumbnail()).unwrap();
    drop(file);
    assert_eq!(summary(path(&dir)).unwrap().thumbnail, Some(thumbnail()));
    let conn = Connection::open(path(&dir)).unwrap();
    let listed: i64 = conn
        .query_row(
            "SELECT count(*) FROM gpkg_contents c JOIN gpkg_extensions e USING (table_name)
             WHERE table_name = 'isotherm_thumbnail' AND c.data_type = 'isotherm'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(listed, 1);
}

#[test]
fn set_thumbnail_then_summary_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = WorldFile::create(path(&dir), &world(), "").unwrap();
    assert_eq!(
        summary(path(&dir)).unwrap(),
        Summary {
            name: "Tethys".to_owned(),
            thumbnail: None,
            run: RunStatus::None,
        }
    );
    file.set_thumbnail(&thumbnail()).unwrap();
    let mut other = thumbnail();
    other.rgba.reverse();
    file.set_thumbnail(&other).unwrap();
    assert!(!file.can_undo());
    assert_eq!(
        summary(path(&dir)).unwrap(),
        Summary {
            name: "Tethys".to_owned(),
            thumbnail: Some(other),
            run: RunStatus::None,
        }
    );
}

#[test]
fn summary_does_not_change_an_old_file() {
    let dir = tempfile::tempdir().unwrap();
    WorldFile::create(path(&dir), &world(), "").unwrap();
    make_v2(&path(&dir));
    let before = std::fs::read(path(&dir)).unwrap();
    let read = summary(path(&dir)).unwrap();
    assert_eq!(read.name, "Tethys");
    assert_eq!(read.thumbnail, None);
    assert_eq!(std::fs::read(path(&dir)).unwrap(), before);
    assert_eq!(file_version(&path(&dir)), "2");
}

#[test]
fn summary_of_a_file_that_is_not_a_world_is_refused() {
    let dir = tempfile::tempdir().unwrap();

    let plain = dir.path().join("plain.sqlite");
    Connection::open(&plain)
        .unwrap()
        .execute_batch("CREATE TABLE t (x INTEGER)")
        .unwrap();
    assert!(matches!(summary(&plain), Err(StoreError::NotAWorld)));

    let vale = dir.path().join("vale.gpkg");
    Connection::open(&vale)
        .unwrap()
        .execute_batch(
            "PRAGMA application_id = 1196444487;
             PRAGMA user_version = 10300;
             CREATE TABLE gpkg_contents (table_name TEXT PRIMARY KEY, data_type TEXT NOT NULL);
             CREATE TABLE vale_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO vale_meta VALUES ('format_version', '43');
             CREATE TABLE vale_world (name TEXT NOT NULL);
             INSERT INTO vale_world VALUES ('Vale world');",
        )
        .unwrap();
    assert!(matches!(summary(&vale), Err(StoreError::NotAWorld)));

    let text = dir.path().join("text.gpkg");
    std::fs::write(
        &text,
        "not a database, but long enough to be read as a header ".repeat(4),
    )
    .unwrap();
    assert!(matches!(summary(&text), Err(StoreError::NotAWorld)));
}

#[test]
fn summary_of_a_newer_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    WorldFile::create(path(&dir), &world(), "").unwrap();
    Connection::open(path(&dir))
        .unwrap()
        .execute(
            "UPDATE isotherm_meta SET value = ?1 WHERE key = 'format_version'",
            [(FORMAT_VERSION + 1).to_string()],
        )
        .unwrap();
    assert!(matches!(
        summary(path(&dir)),
        Err(StoreError::NewerFormat { .. })
    ));
}

#[test]
fn set_name_then_open_and_summary_give_the_new_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = WorldFile::create(path(&dir), &world(), "").unwrap();
    file.set_name("Nereid").unwrap();
    assert!(!file.can_undo());
    drop(file);
    assert_eq!(reopen(&path(&dir)).1.name, "Nereid");
    assert_eq!(summary(path(&dir)).unwrap().name, "Nereid");
}

#[test]
fn summary_gives_the_run_status() {
    let dir = tempfile::tempdir().unwrap();
    let world = world();
    let mut file = WorldFile::create(path(&dir), &world, "").unwrap();
    let run = || summary(path(&dir)).unwrap().run;
    assert_eq!(run(), RunStatus::None);
    let mut model = isotherm_sim::Model::new(&world, 4);
    model.set_settings_key(file.settings_key(4).unwrap());
    model.run(3);
    // A file does not keep the clear sky.
    let state = isotherm_sim::RunState {
        clear: Default::default(),
        ..model.snapshot()
    };

    file.save_run(&state).unwrap();
    assert_eq!(run(), RunStatus::Paused);
    assert_eq!(file.run_status().unwrap(), RunStatus::Paused);
    let mut planet = world.planet.clone();
    planet.atmosphere.co2_ppm = 560.0;
    file.save_planet(&planet).unwrap();
    assert_eq!(run(), RunStatus::OutOfDate);
    file.undo().unwrap();
    assert_eq!(run(), RunStatus::Paused);
    file.set_sea_level(world.terrain.sea_level_m, 100.0)
        .unwrap();
    assert_eq!(run(), RunStatus::OutOfDate);
    file.undo().unwrap();
    assert_eq!(run(), RunStatus::Paused);

    for (end, status) in [
        (RunEnd::Stable, RunStatus::Stable),
        (RunEnd::Failed, RunStatus::Failed),
        (RunEnd::Unbalanced, RunStatus::Unbalanced),
    ] {
        let ended = isotherm_sim::RunState {
            end: Some(end),
            ..state.clone()
        };
        file.save_run(&ended).unwrap();
        assert_eq!(run(), status);
        file.redo().unwrap();
        assert_eq!(run(), RunStatus::OutOfDate);
        file.undo().unwrap();
    }

    file.clear_run().unwrap();
    assert_eq!(run(), RunStatus::None);
}

#[test]
fn each_new_terrain_gets_a_revision_and_undo_brings_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = WorldFile::create(path(&dir), &world(), "earth.png").unwrap();
    assert_eq!(file.terrain_revision().unwrap(), 1);
    assert_eq!(file.terrain_source().unwrap(), "earth.png");
    file.replace_terrain(&terrain(2, -100.0, 100.0), "mars.tif")
        .unwrap();
    assert_eq!(file.terrain_revision().unwrap(), 2);
    assert_eq!(file.terrain_source().unwrap(), "mars.tif");
    file.undo().unwrap();
    assert_eq!(file.terrain_revision().unwrap(), 1);
    assert_eq!(file.terrain_source().unwrap(), "earth.png");
    file.redo().unwrap();
    assert_eq!(file.terrain_revision().unwrap(), 2);
    file.undo().unwrap();
    // A new terrain after an undo gets a revision that no terrain had.
    file.replace_terrain(&terrain(3, -100.0, 100.0), "venus.png")
        .unwrap();
    assert_eq!(file.terrain_revision().unwrap(), 3);
    drop(file);
    let (file, _) = reopen(&path(&dir));
    assert_eq!(file.terrain_revision().unwrap(), 3);
    assert_eq!(file.terrain_source().unwrap(), "venus.png");
}

#[test]
fn a_version_3_file_migrates_with_distinct_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let original = world();
    let mut file = WorldFile::create(path(&dir), &original, "").unwrap();
    file.replace_terrain(&terrain(2, -100.0, 100.0), "")
        .unwrap();
    file.replace_terrain(&terrain(3, -100.0, 100.0), "")
        .unwrap();
    drop(file);
    make_v3(&path(&dir));
    assert_eq!(file_version(&path(&dir)), "3");
    assert_eq!(summary(path(&dir)).unwrap().run, RunStatus::None);

    let (mut file, opened) = reopen(&path(&dir));
    assert_eq!(file_version(&path(&dir)), FORMAT_VERSION.to_string());
    assert_same_terrain(&opened.terrain, &terrain(3, -100.0, 100.0));
    assert_eq!(file.load_run().unwrap(), None);
    let mut seen = vec![file.terrain_revision().unwrap()];
    while file.undo().unwrap().is_some() {
        seen.push(file.terrain_revision().unwrap());
    }
    file.replace_terrain(&terrain(4, -100.0, 100.0), "")
        .unwrap();
    seen.push(file.terrain_revision().unwrap());
    let mut distinct = seen.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), seen.len(), "{seen:?}");
    assert_eq!(file.terrain_source().unwrap(), "");
}
