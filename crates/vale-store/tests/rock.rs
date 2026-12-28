//! The rock record and the rock tiles of a raster in the project file.

use std::collections::BTreeMap;
use std::path::PathBuf;

use rusqlite::Connection;
use vale_store::{
    Project, ProjectFile, Raster, RasterId, RasterRock, Restored, RockChanges, RockType, SaveStats,
    StoreError, TileChanges, TileKey, TileReader, World, read_project,
};

mod common;
use common::rock_blob;

/// The rock tiles of a raster: the compressed cells of each tile.
type Rock = BTreeMap<TileKey, Vec<u8>>;

struct RockFile {
    dir: tempfile::TempDir,
    project: Project,
    file: ProjectFile,
    height: RasterId,
}

impl RockFile {
    /// A file with one height layer. `None`: the rock layers are off.
    fn new(rock: Option<RasterRock>) -> RockFile {
        let dir = tempfile::tempdir().unwrap();
        let mut project = Project::new(World::default());
        let height = project.add_raster("Height".into(), 1024, "m".into(), -6000.0, 6000.0);
        project.raster_mut(height).unwrap().rock = rock;
        let file = ProjectFile::create(&dir.path().join("world.gpkg"), &project).unwrap();
        RockFile {
            dir,
            project,
            file,
            height,
        }
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("world.gpkg")
    }

    /// Sets the rock of the height layer.
    fn set(&mut self, rock: Option<RasterRock>) {
        self.project.raster_mut(self.height).unwrap().rock = rock;
    }

    /// Saves the project with these rock tiles. `None` is plain rock.
    fn try_save(
        &mut self,
        all: bool,
        tiles: &[(TileKey, Option<Vec<u8>>)],
    ) -> Result<SaveStats, StoreError> {
        let tiles = tiles.iter().map(|(key, blob)| (*key, blob.as_deref()));
        let changes = TileChanges {
            raster: self.height,
            all: false,
            put: Vec::new(),
            delete: Vec::new(),
            rock: Some(RockChanges {
                all,
                tiles: tiles.collect(),
            }),
        };
        self.file.save_tiles(&self.project, &[changes])
    }

    fn save(&mut self, all: bool, tiles: &[(TileKey, Option<Vec<u8>>)]) -> SaveStats {
        self.try_save(all, tiles).unwrap()
    }

    /// Closes and opens the file.
    fn reopen(&mut self) {
        let (file, project) = ProjectFile::open(&self.path()).unwrap();
        (self.file, self.project) = (file, project);
    }

    fn raster(&self) -> &Raster {
        self.file.project().raster(self.height).unwrap()
    }

    fn rock(&self) -> Rock {
        let mut rock = Rock::new();
        for (face, row) in (0..6).flat_map(|face| (0..4).map(move |row| (face, row))) {
            self.file
                .load_rock_row(self.raster(), face, row, |key, blob| {
                    rock.insert(key, blob);
                })
                .unwrap();
        }
        assert_eq!(self.file.rock_tiles(self.height).unwrap(), rock.len());
        rock
    }

    fn undo_rows(&self) -> i64 {
        let conn = Connection::open(self.path()).unwrap();
        conn.query_row("SELECT count(*) FROM vale_undo_rock_tile", [], |r| r.get(0))
            .unwrap()
    }
}

fn key(face: u8, column: u32, row: u32) -> TileKey {
    TileKey {
        level: 0,
        face,
        column,
        row,
    }
}

/// Rock with the types that `rock_blob` names.
fn rock(cell: u32) -> RasterRock {
    let kind = |number, hardness| RockType { number, hardness };
    RasterRock {
        cell,
        types: vec![kind(1, 0.05), kind(200, 1.0 / 3.0)],
    }
}

/// `rock` with a type more.
fn more_rock(cell: u32) -> RasterRock {
    let mut more = rock(cell);
    more.types.push(RockType {
        number: 255,
        hardness: 1.0,
    });
    more
}

/// The rock tiles that an undo or a redo changed.
fn restored(restored: &Restored) -> BTreeMap<TileKey, Option<Vec<u8>>> {
    let tiles = restored.rock.iter();
    tiles.map(|(_, key, blob)| (*key, blob.clone())).collect()
}

#[test]
fn the_rock_is_the_same_after_a_close_and_an_open() {
    for cell in [1, 2, 4] {
        let mut w = RockFile::new(Some(rock(cell)));
        let tiles = Rock::from([
            (key(0, 0, 0), rock_blob(cell, 1)),
            (key(0, 3, 2), rock_blob(cell, 2)),
            (key(5, 1, 3), rock_blob(cell, 3)),
        ]);
        let puts: Vec<_> = (tiles.iter()).map(|(k, b)| (*k, Some(b.clone()))).collect();
        let stats = w.save(false, &puts);
        assert_eq!((stats.rock_written, stats.rock_deleted), (3, 0));
        w.reopen();
        assert_eq!(w.raster().rock, Some(rock(cell)));
        assert_eq!(w.rock(), tiles, "cell {cell}");
        assert!(w.file.rock_tile_bytes(w.height).unwrap() > 0);

        let (reader, project): (TileReader, _) = read_project(&w.path()).unwrap();
        let mut row = Vec::new();
        let raster = project.raster(w.height).unwrap();
        reader
            .load_rock_row(raster, 0, 2, |k, b| row.push((k, b)))
            .unwrap();
        assert_eq!(row, [(key(0, 3, 2), rock_blob(cell, 2))]);
        assert_eq!(reader.rock_tiles(w.height).unwrap(), 3);
    }
}

#[test]
fn a_save_writes_only_the_changed_rock_tiles() {
    let mut w = RockFile::new(Some(rock(2)));
    let tile = |n| Some(rock_blob(2, n));
    w.save(false, &[(key(0, 0, 0), tile(1)), (key(0, 1, 0), tile(2))]);

    // The same rock and a plain tile in a plain place are not changes.
    w.save(false, &[(key(1, 0, 0), None), (key(0, 0, 0), tile(1))]);
    w.file.undo().unwrap().unwrap();
    assert!(!w.file.can_undo());
    w.file.redo().unwrap().unwrap();

    // A plain tile removes the row.
    let stats = w.save(false, &[(key(0, 0, 0), None)]);
    assert_eq!((stats.rock_written, stats.rock_deleted), (0, 1));
    assert_eq!(w.rock(), Rock::from([(key(0, 1, 0), rock_blob(2, 2))]));

    // With `all`, the rock is the rock of the save.
    let before = w.rock();
    let stats = w.save(true, &[(key(2, 0, 0), tile(4)), (key(3, 0, 0), None)]);
    assert_eq!((stats.rock_written, stats.rock_deleted), (1, 1));
    assert_eq!(w.rock(), Rock::from([(key(2, 0, 0), rock_blob(2, 4))]));
    w.file.undo().unwrap().unwrap();
    assert_eq!(w.rock(), before);
}

/// A save of only rock is one undo step. An undo and a redo put back the
/// rock and the types, also after the file closes and opens.
#[test]
fn undo_and_redo_restore_the_rock() {
    for reopen in [false, true] {
        let mut w = RockFile::new(Some(rock(2)));
        let (a, b, c) = (key(0, 0, 0), key(0, 1, 0), key(4, 2, 2));
        let first = [(a, Some(rock_blob(2, 1))), (b, Some(rock_blob(2, 2)))];
        w.save(false, &first);
        let old = w.rock();
        w.set(Some(more_rock(2)));
        let second = [
            (a, Some(rock_blob(2, 9))),
            (b, None),
            (c, Some(rock_blob(2, 5))),
        ];
        w.save(false, &second);
        let new = w.rock();
        if reopen {
            w.reopen();
        }

        let undo = w.file.undo().unwrap().unwrap();
        assert!(undo.tiles.is_empty());
        assert!(undo.rock.iter().all(|(id, _, _)| *id == w.height));
        let want = BTreeMap::from([
            (a, Some(rock_blob(2, 1))),
            (b, Some(rock_blob(2, 2))),
            (c, None),
        ]);
        assert_eq!(restored(&undo), want);
        assert_eq!(w.rock(), old);
        assert_eq!(w.raster().rock, Some(rock(2)));
        if reopen {
            w.reopen();
        }

        let redo = w.file.redo().unwrap().unwrap();
        assert_eq!(restored(&redo), BTreeMap::from(second));
        assert_eq!(w.rock(), new);
        assert_eq!(w.raster().rock, Some(more_rock(2)));

        w.file.undo().unwrap().unwrap();
        w.file.undo().unwrap().unwrap();
        assert!(!w.file.can_undo());
        assert_eq!(w.rock(), Rock::new());
    }
}

#[test]
fn the_rock_of_the_undo_steps_has_the_size_limit_of_the_log() {
    let mut w = RockFile::new(Some(rock(1)));
    let at = key(0, 0, 0);
    w.save(false, &[(at, Some(rock_blob(1, 1)))]);
    assert_eq!((w.undo_rows(), w.file.undo_bytes()), (1, 0));
    let tile = w.file.rock_tile_bytes(w.height).unwrap();
    w.save(false, &[(at, Some(rock_blob(1, 2)))]);
    assert_eq!((w.undo_rows(), w.file.undo_bytes()), (2, tile));

    // The step of the third save is in the limit, and the older steps go.
    let tile = w.file.rock_tile_bytes(w.height).unwrap();
    w.file.set_undo_limit(tile);
    w.save(false, &[(at, Some(rock_blob(1, 3)))]);
    assert_eq!((w.undo_rows(), w.file.undo_bytes()), (1, tile));
    w.file.undo().unwrap().unwrap();
    assert_eq!(w.rock(), Rock::from([(at, rock_blob(1, 2))]));
    assert!(!w.file.can_undo());

    // A save with no undo step empties the log and keeps the rock.
    w.file.save_base(&w.project).unwrap();
    assert_eq!((w.undo_rows(), w.file.undo_bytes()), (0, 0));
    assert_eq!(w.file.rock_tiles(w.height).unwrap(), 1);
}

#[test]
fn a_new_size_and_rock_off_and_a_removed_layer_keep_the_rock_for_the_undo() {
    let edits: [fn(&mut Project, RasterId); 4] = [
        |p, id| p.raster_mut(id).unwrap().face_size = 512,
        |p, id| p.raster_mut(id).unwrap().rock = Some(rock(4)),
        |p, id| p.raster_mut(id).unwrap().rock = None,
        |p, id| assert!(p.remove_raster(id).is_some()),
    ];
    for (i, edit) in edits.into_iter().enumerate() {
        let mut w = RockFile::new(Some(rock(2)));
        w.save(
            false,
            &[
                (key(0, 0, 0), Some(rock_blob(2, 1))),
                (key(5, 1, 1), Some(rock_blob(2, 2))),
            ],
        );
        let old = w.rock();
        edit(&mut w.project, w.height);
        let stats = w.file.save_tiles(&w.project, &[]).unwrap();
        assert_eq!((stats.rock_written, stats.rock_deleted), (0, 2), "edit {i}");
        assert_eq!(w.file.rock_tiles(w.height).unwrap(), 0, "edit {i}");

        w.reopen();
        let undo = w.file.undo().unwrap().unwrap();
        let images = restored(&undo).into_iter();
        let images: Rock = images.map(|(key, tile)| (key, tile.unwrap())).collect();
        assert_eq!(images, old, "edit {i}");
        assert_eq!(w.rock(), old, "edit {i}");
        assert_eq!(w.raster().rock, Some(rock(2)), "edit {i}");
        let redo = w.file.redo().unwrap().unwrap();
        assert_eq!(redo.rock.len(), 2, "edit {i}");
        assert!(redo.rock.iter().all(|(_, _, blob)| blob.is_none()));
        assert_eq!(w.file.rock_tiles(w.height).unwrap(), 0, "edit {i}");
        assert_eq!(w.file.project(), &w.project, "edit {i}");
    }
}

#[test]
fn an_undo_of_rock_on_turns_the_rock_off() {
    let mut w = RockFile::new(None);
    // A layer with the rock off has no tiles, also with a list of keys.
    assert_eq!(w.save(true, &[]), SaveStats::default());
    assert_eq!(w.save(false, &[(key(0, 0, 0), None)]), SaveStats::default());
    let save = w.try_save(false, &[(key(0, 0, 0), Some(rock_blob(2, 1)))]);
    assert!(matches!(save, Err(StoreError::Corrupt(_))));
    w.reopen();
    assert_eq!(w.raster().rock, None);

    w.set(Some(rock(2)));
    let at = key(3, 1, 0);
    w.save(true, &[(at, Some(rock_blob(2, 1)))]);
    let new = w.rock();
    assert_eq!(new.len(), 1);
    let undo = w.file.undo().unwrap().unwrap();
    assert_eq!(undo.rock, [(w.height, at, None)]);
    assert_eq!(w.raster().rock, None);
    assert_eq!(w.rock(), Rock::new());
    assert!(!w.file.can_undo());
    w.file.redo().unwrap().unwrap();
    assert_eq!(w.raster().rock, Some(rock(2)));
    assert_eq!(w.rock(), new);
}

/// One save can change the size of a cell and write rock with the new size.
#[test]
fn an_undo_of_a_new_cell_size_restores_the_rock_of_the_old_size() {
    let mut w = RockFile::new(Some(rock(2)));
    let at = key(0, 0, 0);
    w.save(false, &[(at, Some(rock_blob(2, 1)))]);
    w.set(Some(rock(4)));
    w.save(true, &[(at, Some(rock_blob(4, 1)))]);
    assert_eq!(w.rock(), Rock::from([(at, rock_blob(4, 1))]));
    let undo = w.file.undo().unwrap().unwrap();
    let want = BTreeMap::from([(at, Some(rock_blob(2, 1)))]);
    assert_eq!(restored(&undo), want);
    let redo = w.file.redo().unwrap().unwrap();
    let want = BTreeMap::from([(at, Some(rock_blob(4, 1)))]);
    assert_eq!(restored(&redo), want);
}

#[test]
fn the_types_have_named_fields() {
    let w = RockFile::new(Some(rock(2)));
    let conn = Connection::open(w.path()).unwrap();
    let (cell, types): (u32, String) = conn
        .query_row("SELECT rock_cell, rock_types FROM vale_raster", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(cell, 2);
    assert_eq!(
        types,
        r#"{"types":[{"hardness":0.05,"number":1},{"hardness":0.3333333333333333,"number":200}]}"#
    );
}

/// The least and the largest values of a type, and a layer with only plain
/// rock.
#[test]
fn the_limits_of_the_types_survive_a_close_and_an_open() {
    let kind = |number, hardness| RockType { number, hardness };
    for types in [vec![], vec![kind(255, 0.0), kind(1, 1.0)]] {
        let rock = RasterRock { cell: 1, types };
        let mut w = RockFile::new(Some(rock.clone()));
        w.reopen();
        assert_eq!(w.raster().rock, Some(rock));
    }
}

#[test]
fn rock_that_a_layer_cannot_have_is_not_saved() {
    let mut w = RockFile::new(Some(rock(2)));
    w.save(false, &[(key(0, 0, 0), Some(rock_blob(2, 1)))]);
    let old = w.rock();
    let edits: [fn(&mut RasterRock); 6] = [
        |rock| rock.cell = 0,
        |rock| rock.cell = 3,
        |rock| rock.types[0].number = 200,
        |rock| rock.types[0].number = 0,
        |rock| rock.types[0].hardness = f64::NAN,
        |rock| rock.types[0].hardness = 1.5,
    ];
    for (i, edit) in edits.into_iter().enumerate() {
        let mut bad = rock(2);
        edit(&mut bad);
        w.set(Some(bad));
        let save = w.file.save(&w.project);
        assert!(matches!(save, Err(StoreError::Corrupt(_))), "edit {i}");
    }
    w.set(Some(rock(2)));
    // A tile with cells of another size, and one with another codec.
    let mut codec = rock_blob(2, 1);
    codec[0] = 1;
    for bad in [rock_blob(4, 1), codec] {
        let tiles = [
            (key(0, 1, 0), Some(rock_blob(2, 2))),
            (key(0, 2, 0), Some(bad)),
        ];
        let save = w.try_save(true, &tiles);
        assert!(matches!(save, Err(StoreError::Corrupt(_))));
    }
    w.reopen();
    assert_eq!(w.rock(), old);
}

/// Values of a blob in SQL that are not a rock tile with cells of 2 texels.
const BAD_BLOBS: [&str; 6] = [
    "x''",
    "x'02'",
    "x'020201000000'",
    "x'02020000000000'",
    "x'02040100000000'",
    "zeroblob(100000)",
];

#[test]
fn a_damaged_rock_tile_is_an_error() {
    let mut w = RockFile::new(Some(rock(2)));
    w.save(false, &[(key(0, 0, 0), Some(rock_blob(2, 1)))]);
    let conn = Connection::open(w.path()).unwrap();
    let read = |w: &RockFile| w.file.load_rock_row(w.raster(), 0, 0, |_, _| {});
    read(&w).unwrap();
    for blob in BAD_BLOBS {
        let sql = format!("UPDATE vale_rock_tile SET data = {blob}");
        conn.execute(&sql, []).unwrap();
        assert!(matches!(read(&w), Err(StoreError::Corrupt(_))), "{blob}");
    }
}

/// An undo or a redo with a damaged rock tile changes nothing.
#[test]
fn a_damaged_rock_tile_in_the_undo_log_stops_the_step() {
    let mut w = RockFile::new(Some(rock(2)));
    let (a, b) = (key(0, 0, 0), key(3, 1, 1));
    let tile = |n| Some(rock_blob(2, n));
    w.save(false, &[(a, tile(1)), (b, tile(2))]);
    w.project.world.name = "Next".into();
    w.save(false, &[(a, tile(3)), (b, tile(4))]);
    let conn = Connection::open(w.path()).unwrap();
    for redo in [false, true] {
        let image: Vec<u8> = conn
            .query_row(
                "SELECT data FROM vale_undo_rock_tile WHERE step_id = 2 AND face = 3",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let set = "UPDATE vale_undo_rock_tile SET data = ?1 WHERE step_id = 2 AND face = 3";
        let (rock, project) = (w.rock(), w.file.project().clone());
        for blob in BAD_BLOBS {
            conn.execute(&set.replace("?1", blob), []).unwrap();
            let bytes = std::fs::read(w.path()).unwrap();
            let step = if redo { w.file.redo() } else { w.file.undo() };
            assert!(matches!(step, Err(StoreError::Corrupt(_))), "{blob}");
            assert_eq!(std::fs::read(w.path()).unwrap(), bytes, "{blob}");
            assert_eq!(w.rock(), rock);
            assert_eq!(w.file.project(), &project);
            assert_eq!((w.file.can_undo(), w.file.can_redo()), (true, redo));
        }
        conn.execute(set, [image]).unwrap();
        let step = if redo { w.file.redo() } else { w.file.undo() };
        assert_eq!(step.unwrap().unwrap().rock.len(), 2);
        assert_ne!(w.rock(), rock);
    }
}

#[test]
fn a_damaged_rock_record_is_an_error() {
    let mut w = RockFile::new(Some(rock(2)));
    let conn = Connection::open(w.path()).unwrap();
    let set = |cell: Option<i64>, types: Option<&str>| {
        conn.execute(
            "UPDATE vale_raster SET rock_cell = ?1, rock_types = ?2",
            rusqlite::params![cell, types],
        )
        .unwrap();
    };
    let kind =
        |number: &str, hardness: &str| format!(r#"{{"number":{number},"hardness":{hardness}}}"#);
    let with = |types: &[String]| format!(r#"{{"types":[{}]}}"#, types.join(","));
    let one = |number: &str, hardness: &str| with(&[kind(number, hardness)]);
    let two = |a: &str, b: &str| with(&[kind(a, "0"), kind(b, "0")]);
    let good = two("1", "255");

    let open = |path: &std::path::Path| ProjectFile::open(path).map(|_| ());
    set(Some(2), Some(&good));
    open(&w.path()).unwrap();
    for (cell, types) in [
        (None, Some(good.as_str())),
        (Some(2), None),
        (Some(0), Some(&good)),
        (Some(3), Some(&good)),
        (Some(-2), Some(&good)),
        (Some(1 << 40), Some(&good)),
    ] {
        set(cell, types);
        let open = open(&w.path());
        assert!(matches!(open, Err(StoreError::Corrupt(_))), "{cell:?}");
    }
    for types in [
        String::new(),
        "rock".into(),
        "null".into(),
        "[]".into(),
        "{}".into(),
        "[".repeat(100_000),
        good[..good.len() - 1].into(),
        r#"{"types":{}}"#.into(),
        r#"{"types":[{}]}"#.into(),
        r#"{"types":[{"number":1}]}"#.into(),
        r#"{"types":[{"hardness":0}]}"#.into(),
        two("1", "1"),
        one("0", "0"),
        one("256", "0"),
        one("-1", "0"),
        one("2.5", "0"),
        one("null", "0"),
        one("1", "-0.5"),
        one("1", "1.5"),
        one("1", "1e400"),
        one("1", "null"),
    ] {
        set(Some(2), Some(&types));
        let open = open(&w.path());
        let start: String = types.chars().take(200).collect();
        assert!(matches!(open, Err(StoreError::Corrupt(_))), "{start}");
    }

    // With both columns empty, the rock is off, and the reader takes no tile
    // that is still in the file.
    set(None, None);
    conn.execute("INSERT INTO vale_rock_tile VALUES (0, 0, 0, 0, x'01')", [])
        .unwrap();
    w.reopen();
    assert_eq!(w.raster().rock, None);
    let row = w.file.load_rock_row(w.raster(), 0, 0, |_, _| panic!());
    row.unwrap();
    // The rock that comes next does not get such a tile.
    w.set(Some(rock(2)));
    w.file.save(&w.project).unwrap();
    assert_eq!(w.rock(), Rock::new());
}

/// The undo image of the raster of the format 1 fixture, as an app of format 1
/// stored it.
const FORMAT_1_IMAGE: &str = "\
014d8bb10d80300c04cf4830117d1034ac114449028205b20873d0321a6f892296df67bffc783560\
4092e078de9f83b3d558625e2fb1ea123a5d793f53dc3cebbfd23cc92518e5d6d68f50821cb30f";

/// An undo step that format 1 wrote restores the raster with the rock off, and
/// the redo restores the rock.
#[test]
fn an_undo_step_of_format_1_turns_the_rock_off() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("world.gpkg");
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/format-1.gpkg"),
        &path,
    )
    .unwrap();
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(&format!(
        "UPDATE vale_raster SET opacity = 0.5;
         INSERT INTO vale_undo_step (id, redo, bytes) VALUES (100, 0, 0);
         INSERT INTO vale_undo_record (step_id, kind, id, data)
           VALUES (100, 'raster', 0, x'{FORMAT_1_IMAGE}');"
    ))
    .unwrap();
    drop(conn);

    let (mut file, mut project) = ProjectFile::open(&path).unwrap();
    let raster = project.rasters()[0].clone();
    assert_eq!((raster.opacity, &raster.rock), (0.5, &None));
    // The image is from before the change of the opacity.
    let old = Raster {
        opacity: 1.0,
        ..raster.clone()
    };
    file.undo().unwrap().unwrap();
    assert_eq!(file.project().rasters(), std::slice::from_ref(&old));
    file.redo().unwrap().unwrap();
    assert_eq!(file.project(), &project);

    project.raster_mut(raster.id).unwrap().rock = Some(rock(2));
    file.save(&project).unwrap();
    drop(file);
    let (mut file, _) = ProjectFile::open(&path).unwrap();
    file.undo().unwrap().unwrap();
    assert_eq!(file.project().rasters(), [raster]);
    file.undo().unwrap().unwrap();
    assert_eq!(file.project().rasters(), [old]);
    file.redo().unwrap().unwrap();
    file.redo().unwrap().unwrap();
    assert_eq!(file.project(), &project);
}

/// No raster has the ID that marks an undo image with a version.
#[test]
fn a_raster_id_that_is_the_marker_of_an_undo_image_is_an_error() {
    for sql in [
        "UPDATE vale_raster SET id = 4294967295; UPDATE vale_layer SET raster_id = 4294967295",
        "UPDATE vale_meta SET value = '4294967295' WHERE key = 'next_raster_id'",
    ] {
        let w = RockFile::new(None);
        let conn = Connection::open(w.path()).unwrap();
        conn.execute_batch(sql).unwrap();
        let open = ProjectFile::open(&w.path()).map(|_| ());
        assert!(matches!(open, Err(StoreError::Corrupt(_))), "{sql}");
    }
}
