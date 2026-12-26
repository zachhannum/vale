//! The rock columns and the rock tiles of a raster in the project file.

use std::collections::BTreeMap;
use std::path::PathBuf;

use rusqlite::Connection;
use vale_store::{
    Project, ProjectFile, Raster, RasterId, Restored, RockChanges, RockColumn, RockLayer,
    SaveStats, StoreError, TileChanges, TileKey, TileReader, World, read_project, rock_tile,
};

/// The rock tiles of a raster: the planes of each tile.
type Rock = BTreeMap<TileKey, Vec<u8>>;

struct RockFile {
    dir: tempfile::TempDir,
    project: Project,
    file: ProjectFile,
    height: RasterId,
}

impl RockFile {
    fn new(cell: u32) -> RockFile {
        let dir = tempfile::tempdir().unwrap();
        let mut project = Project::new(World::default());
        let height = project.add_raster("Height".into(), 1024, "m".into(), -6000.0, 6000.0);
        project.raster_mut(height).unwrap().rock_cell = cell;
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

    /// Saves the project with these rock tiles. `None` is plain rock.
    fn save(&mut self, all: bool, tiles: &[(TileKey, Option<Vec<u8>>)]) -> SaveStats {
        let read = |key: TileKey| {
            let tile = tiles.iter().find(|(k, _)| *k == key);
            tile.unwrap().1.clone()
        };
        let changes = TileChanges {
            raster: self.height,
            all: false,
            put: Vec::new(),
            delete: Vec::new(),
            rock: Some(RockChanges {
                all,
                keys: tiles.iter().map(|(key, _)| *key).collect(),
                read: &read,
            }),
        };
        self.file.save_tiles(&self.project, &[changes]).unwrap()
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
                .load_rock_row(self.raster(), face, row, |key, planes| {
                    rock.insert(key, planes);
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

/// Layered rock with a top that goes from below sea level to above it.
fn planes(cell: u32, seed: u8) -> Vec<u8> {
    let side = 256 / cell as usize;
    let tops: Vec<[u8; 2]> = (0..side * side)
        .map(|i| ((i % side) as i16 * 9 - 700 + i16::from(seed)).to_le_bytes())
        .collect();
    let mut out = vec![1; side * side];
    out.extend(tops.iter().map(|t| t[0]));
    out.extend(tops.iter().map(|t| t[1]));
    out.extend((0..side * side).map(|i| (i % 251) as u8));
    out.extend(vec![seed; side * side]);
    out
}

fn columns() -> Vec<RockColumn> {
    let layer = |thickness, hardness| RockLayer {
        thickness,
        hardness,
    };
    vec![
        vec![layer(260.1, 0.05), layer(1.0 / 3.0, 1.0), layer(0.0, 0.7)],
        vec![layer(0.0, 0.3)],
    ]
}

/// The planes of the rock tiles that an undo or a redo changed.
fn restored(restored: &Restored, cell: u32) -> BTreeMap<TileKey, Option<Vec<u8>>> {
    let decode = |blob: &Vec<u8>| rock_tile::decode(blob, cell).unwrap();
    let tiles = restored.rock.iter();
    tiles
        .map(|(_, key, blob)| (*key, blob.as_ref().map(decode)))
        .collect()
}

#[test]
fn the_rock_is_the_same_after_a_close_and_an_open() {
    for cell in [1, 2, 4] {
        let mut w = RockFile::new(cell);
        w.project.raster_mut(w.height).unwrap().rock_columns = columns();
        let rock = Rock::from([
            (key(0, 0, 0), planes(cell, 1)),
            (key(0, 3, 2), planes(cell, 2)),
            (key(5, 1, 3), planes(cell, 3)),
        ]);
        let tiles: Vec<_> = rock.iter().map(|(k, p)| (*k, Some(p.clone()))).collect();
        let stats = w.save(false, &tiles);
        assert_eq!((stats.rock_written, stats.rock_deleted), (3, 0));
        w.reopen();
        assert_eq!(w.raster().rock_cell, cell);
        assert_eq!(w.raster().rock_columns, columns());
        assert_eq!(w.rock(), rock, "cell {cell}");
        assert!(w.file.rock_tile_bytes(w.height).unwrap() > 0);

        let (reader, project): (TileReader, _) = read_project(&w.path()).unwrap();
        let mut row = Vec::new();
        let raster = project.raster(w.height).unwrap();
        reader
            .load_rock_row(raster, 0, 2, |k, p| row.push((k, p)))
            .unwrap();
        assert_eq!(row, [(key(0, 3, 2), planes(cell, 2))]);
        assert_eq!(reader.rock_tiles(w.height).unwrap(), 3);
    }
}

#[test]
fn a_save_writes_only_the_changed_rock_tiles() {
    let mut w = RockFile::new(2);
    let tile = |n| Some(planes(2, n));
    w.save(false, &[(key(0, 0, 0), tile(1)), (key(0, 1, 0), tile(2))]);

    // The same rock and plain rock in a plain place are not changes.
    w.save(false, &[(key(1, 0, 0), None), (key(0, 0, 0), tile(1))]);
    w.file.undo().unwrap().unwrap();
    assert!(!w.file.can_undo());
    w.file.redo().unwrap().unwrap();

    // Plain rock removes the row.
    let stats = w.save(false, &[(key(0, 0, 0), None)]);
    assert_eq!((stats.rock_written, stats.rock_deleted), (0, 1));
    assert_eq!(w.rock(), Rock::from([(key(0, 1, 0), planes(2, 2))]));

    // With `all`, the rock is the rock of the save.
    let before = w.rock();
    let stats = w.save(true, &[(key(2, 0, 0), tile(4)), (key(3, 0, 0), None)]);
    assert_eq!((stats.rock_written, stats.rock_deleted), (1, 1));
    assert_eq!(w.rock(), Rock::from([(key(2, 0, 0), planes(2, 4))]));
    w.file.undo().unwrap().unwrap();
    assert_eq!(w.rock(), before);
}

/// A save of only rock is one undo step. An undo and a redo put back the
/// rock and the columns, also after the file closes and opens.
#[test]
fn undo_and_redo_restore_the_rock() {
    for reopen in [false, true] {
        let mut w = RockFile::new(2);
        let (a, b, c) = (key(0, 0, 0), key(0, 1, 0), key(4, 2, 2));
        let first = [(a, Some(planes(2, 1))), (b, Some(planes(2, 2)))];
        w.save(false, &first);
        let old = w.rock();
        w.project.raster_mut(w.height).unwrap().rock_columns = columns();
        let second = [(a, Some(planes(2, 9))), (b, None), (c, Some(planes(2, 5)))];
        w.save(false, &second);
        let new = w.rock();
        if reopen {
            w.reopen();
        }

        let undo = w.file.undo().unwrap().unwrap();
        assert!(undo.tiles.is_empty());
        assert!(undo.rock.iter().all(|(id, _, _)| *id == w.height));
        let want = BTreeMap::from([(a, Some(planes(2, 1))), (b, Some(planes(2, 2))), (c, None)]);
        assert_eq!(restored(&undo, 2), want);
        assert_eq!(w.rock(), old);
        assert!(w.raster().rock_columns.is_empty());
        if reopen {
            w.reopen();
        }

        let redo = w.file.redo().unwrap().unwrap();
        assert_eq!(restored(&redo, 2), BTreeMap::from(second));
        assert_eq!(w.rock(), new);
        assert_eq!(w.raster().rock_columns, columns());

        w.file.undo().unwrap().unwrap();
        w.file.undo().unwrap().unwrap();
        assert!(!w.file.can_undo());
        assert_eq!(w.rock(), Rock::new());
    }
}

#[test]
fn the_rock_of_the_undo_steps_has_the_size_limit_of_the_log() {
    let mut w = RockFile::new(1);
    let at = key(0, 0, 0);
    w.save(false, &[(at, Some(planes(1, 1)))]);
    assert_eq!((w.undo_rows(), w.file.undo_bytes()), (1, 0));
    let tile = w.file.rock_tile_bytes(w.height).unwrap();
    w.save(false, &[(at, Some(planes(1, 2)))]);
    assert_eq!((w.undo_rows(), w.file.undo_bytes()), (2, tile));

    // The step of the third save is in the limit, and the older steps go.
    let tile = w.file.rock_tile_bytes(w.height).unwrap();
    w.file.set_undo_limit(tile);
    w.save(false, &[(at, Some(planes(1, 3)))]);
    assert_eq!((w.undo_rows(), w.file.undo_bytes()), (1, tile));
    w.file.undo().unwrap().unwrap();
    assert_eq!(w.rock(), Rock::from([(at, planes(1, 2))]));
    assert!(!w.file.can_undo());

    // A save with no undo step empties the log and keeps the rock.
    w.file.save_base(&w.project).unwrap();
    assert_eq!((w.undo_rows(), w.file.undo_bytes()), (0, 0));
    assert_eq!(w.file.rock_tiles(w.height).unwrap(), 1);
}

#[test]
fn a_new_size_and_a_removed_layer_keep_the_rock_for_the_undo() {
    let edits: [fn(&mut Project, RasterId); 3] = [
        |p, id| p.raster_mut(id).unwrap().face_size = 512,
        |p, id| p.raster_mut(id).unwrap().rock_cell = 4,
        |p, id| assert!(p.remove_raster(id).is_some()),
    ];
    for (i, edit) in edits.into_iter().enumerate() {
        let mut w = RockFile::new(2);
        w.project.raster_mut(w.height).unwrap().rock_columns = columns();
        w.save(false, &[(key(0, 0, 0), Some(planes(2, 1)))]);
        let old = w.rock();
        edit(&mut w.project, w.height);
        let stats = w.file.save_tiles(&w.project, &[]).unwrap();
        assert_eq!((stats.rock_written, stats.rock_deleted), (0, 1), "edit {i}");
        assert_eq!(w.file.rock_tiles(w.height).unwrap(), 0, "edit {i}");

        w.file.undo().unwrap().unwrap();
        assert_eq!(w.rock(), old, "edit {i}");
        assert_eq!(w.raster().rock_columns, columns(), "edit {i}");
        w.file.redo().unwrap().unwrap();
        assert_eq!(w.file.rock_tiles(w.height).unwrap(), 0, "edit {i}");
        assert_eq!(w.file.project(), &w.project, "edit {i}");
    }
}

/// One save can change the size of a cell and write rock with the new size.
#[test]
fn an_undo_of_a_new_cell_size_restores_the_rock_of_the_old_size() {
    let mut w = RockFile::new(2);
    let at = key(0, 0, 0);
    w.save(false, &[(at, Some(planes(2, 1)))]);
    w.project.raster_mut(w.height).unwrap().rock_cell = 4;
    w.save(true, &[(at, Some(planes(4, 1)))]);
    assert_eq!(w.rock(), Rock::from([(at, planes(4, 1))]));
    let undo = w.file.undo().unwrap().unwrap();
    let want = BTreeMap::from([(at, Some(planes(2, 1)))]);
    assert_eq!(restored(&undo, w.raster().rock_cell), want);
    let redo = w.file.redo().unwrap().unwrap();
    let want = BTreeMap::from([(at, Some(planes(4, 1)))]);
    assert_eq!(restored(&redo, w.raster().rock_cell), want);
}

#[test]
fn damaged_rock_is_an_error() {
    let mut w = RockFile::new(2);
    w.save(false, &[(key(0, 0, 0), Some(planes(2, 1)))]);
    let conn = Connection::open(w.path()).unwrap();
    conn.execute("UPDATE vale_rock_tile SET data = x'0102'", [])
        .unwrap();
    let read = w.file.load_rock_row(w.raster(), 0, 0, |_, _| {});
    assert!(matches!(read, Err(StoreError::Corrupt(_))));

    let many = format!("[{}]", vec!["[[null,0.5]]"; 256].join(","));
    let set = |cell: i64, columns: &str| {
        conn.execute(
            "UPDATE vale_raster SET rock_cell = ?1, rock_columns = ?2",
            rusqlite::params![cell, columns],
        )
        .unwrap();
    };
    for (cell, columns) in [
        (3, "[]"),
        (0, "[]"),
        (2, "rock"),
        (2, "[[]]"),
        (2, "[[[10,0.5]]]"),
        (2, "[[[null,0.5],[null,0.5]]]"),
        (2, "[[[-1,0.5],[null,0.5]]]"),
        (2, "[[[null,1.5]]]"),
        (2, &many),
    ] {
        set(cell, columns);
        let open = ProjectFile::open(&w.path());
        assert!(matches!(open, Err(StoreError::Corrupt(_))), "{columns}");
    }
    set(2, "[[[10,0.5],[null,0.5]]]");
    assert!(ProjectFile::open(&w.path()).is_ok());
}
