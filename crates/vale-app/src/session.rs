//! The open project file. It saves the project and the changed tiles of each
//! raster layer a short time after a change. Each save is one step of the undo
//! log of the file, and it runs on a thread of its own.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use vale_store::{
    ImageId, Project, ProjectFile, Raster, RasterId, RasterRock, Restored, SaveStats,
    StepSelection, StoreError, TileChanges, TileKey, TileReader, TileTimes,
};
use vale_terrain::{
    Bands, FACES, Heightmap, RockLayer, RockList, RockMap, Stop, StopLine, Variation,
    reduced_face_size,
};

use crate::document::{Document, Tracked};
use crate::files::Files;
use crate::globe::detail::{self, DetailRequest};
use crate::globe::view::GlobeView;
use crate::globe::{DISPLAY_CAP, LoadBlock, reduce_tile, thumbnail};
use crate::raster_style::{
    self, load_image_styles, load_raster_styles, store_image_styles, store_raster_styles,
};
use crate::workcopy::{ValeProject, WorkCopy};

/// The time from a change to its save. One drag of a control changes the
/// project in each frame, and this delay turns the drag into a few saves.
pub const SAVE_DELAY: Duration = Duration::from_millis(500);

/// The largest face size of a heightmap that the app loads.
const MAX_FACE_SIZE: u32 = 16384;

/// The extension of a project file.
pub const EXTENSION: &str = "gpkg";

/// The name of a world in a form that is safe as a file name. An empty name
/// gives an empty text.
pub fn file_stem(name: &str) -> String {
    let safe = |c: char| match c {
        c if c.is_alphanumeric() || " -_".contains(c) => c,
        _ => '_',
    };
    name.trim().chars().map(safe).collect()
}

/// The name of a world as the name of an export file. Each character that
/// a file system refuses becomes `_`. An empty name gives an empty text.
pub fn export_stem(name: &str) -> String {
    let safe = |c: char| match c {
        c if c.is_control() || "/\\:*?\"<>|".contains(c) => '_',
        c => c,
    };
    name.trim().chars().map(safe).collect()
}

/// The path of a new project file in `dir` for a world with this name. No
/// file is at the path.
pub fn new_project_path(dir: &Path, name: &str) -> PathBuf {
    let stem = file_stem(name);
    let stem = if stem.is_empty() { "World" } else { &stem };
    let mut path = dir.join(format!("{stem}.{EXTENSION}"));
    let mut number = 2;
    while path.exists() {
        path = dir.join(format!("{stem} {number}.{EXTENSION}"));
        number += 1;
    }
    path
}

/// The project files in `dir`, each with the time of its last change.
fn project_files(dir: &Path) -> Vec<(std::time::SystemTime, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let files = entries.filter_map(|entry| {
        let path = entry.ok()?.path();
        let project = path.extension().is_some_and(|e| e == EXTENSION);
        let changed = path.metadata().ok()?.modified().ok()?;
        project.then_some((changed, path))
    });
    files.collect()
}

/// The project file in `dir` with the newest change.
pub fn latest_project(dir: &Path) -> Option<PathBuf> {
    project_files(dir).into_iter().max().map(|(_, path)| path)
}

/// A project file and the name of its world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldFile {
    pub path: PathBuf,
    pub name: String,
}

/// The worlds of the project files in `dir`, in the order of their names.
/// A file has the name of the file in place of the name of its world if it
/// does not give its world, or if another file has a world of that name.
pub fn worlds(dir: &Path) -> Vec<WorldFile> {
    worlds_of(project_files(dir).into_iter().map(|(_, path)| path))
}

/// The worlds of these project files, with the names and the order of
/// `worlds`.
pub fn worlds_of(paths: impl IntoIterator<Item = PathBuf>) -> Vec<WorldFile> {
    let mut worlds = named_worlds(paths);
    worlds.sort_by_cached_key(|world| (world.name.to_lowercase(), world.path.clone()));
    worlds
}

/// The worlds of these project files in the order of `paths`, with the names
/// of `worlds`.
pub fn named_worlds(paths: impl IntoIterator<Item = PathBuf>) -> Vec<WorldFile> {
    let stem = |path: &Path| {
        let stem = path.file_stem().unwrap_or_default();
        stem.to_string_lossy().into_owned()
    };
    let files = paths.into_iter().map(|path| {
        let name = ProjectFile::world_name(&path).unwrap_or_else(|_| stem(&path));
        WorldFile { path, name }
    });
    let mut worlds: Vec<WorldFile> = files.collect();
    let names: Vec<String> = worlds.iter().map(|world| world.name.clone()).collect();
    for world in &mut worlds {
        if names.iter().filter(|name| **name == world.name).count() > 1 {
            world.name = stem(&world.path);
        }
    }
    worlds
}

/// The result of a save on its thread: the tile rows that it changed.
type SaveResult = Result<SaveStats, StoreError>;

/// The time between two looks at an undo or a redo that runs.
pub const STEP_POLL: Duration = Duration::from_millis(16);

/// The result of the save thread, or an error if it stopped.
fn join_save(saving: JoinHandle<SaveResult>) -> SaveResult {
    saving
        .join()
        .unwrap_or_else(|_| Err(StoreError::Corrupt("the save stopped".to_string())))
}

/// The result of an undo or a redo on its thread: the result of the save
/// before it, and the tiles that the step put back. `None`: the log had no
/// step.
type StepResult = (Option<SaveResult>, Result<Option<Restored>, StoreError>);

/// An undo or a redo on the thread of the file.
struct Stepping {
    redo: bool,
    thread: Option<JoinHandle<StepResult>>,
    /// The result, after a wait for the thread.
    result: Option<StepResult>,
}

/// The tiles of one raster that a save writes.
struct SavedKeys {
    raster: RasterId,
    /// The save writes all tiles of the raster.
    all: bool,
    keys: Vec<TileKey>,
    /// The save writes all the rock of the raster.
    rock_all: bool,
    rock: Vec<TileKey>,
}

pub struct Session {
    /// The thread of a save holds the lock while it writes.
    file: Arc<Mutex<ProjectFile>>,
    /// The save that runs on its thread.
    saving: Option<JoinHandle<SaveResult>>,
    /// The undo or the redo that runs on its thread, after the save.
    stepping: Option<Stepping>,
    /// The project that the file holds, or that the running save writes.
    saved: Arc<Project>,
    /// The size of the undo log of the file before the running save.
    undo_bytes: u64,
    /// The limit of the size of the undo log of the file.
    undo_limit: u64,
    /// The tiles that the running save writes, for each raster.
    in_flight: Vec<SavedKeys>,
    /// The tiles of the saves that failed. The next save writes them.
    unsaved: Vec<SavedKeys>,
    /// The working copy that holds the database, for a project in a folder
    /// that a sync service owns.
    work: Option<WorkCopy>,
    path: PathBuf,
    /// The thumbnail of the file is older than the project, or the file has
    /// no thumbnail.
    thumbnail_stale: bool,
    /// The time of the first change that the file does not hold.
    changed_at: Option<Instant>,
    /// The last `tick` had `hold`.
    held: bool,
    /// The revision of the project at the last check that found no change.
    /// `None`: the file changed after that check.
    clean: Option<u64>,
    /// The count of the checks of the project for a change.
    checks: u64,
    /// The tile rows that the last save changed.
    last_save: SaveStats,
    /// The count of the saves that changed the file.
    saves: u64,
    /// The tiles that the last undo or redo put back in the file for the
    /// raster layers with no heightmap in its `maps`.
    pub last_restored: Vec<(RasterId, TileKey)>,
    /// The selection from before and from after the change that waits.
    step_selection: Option<(StepSelection, StepSelection)>,
    /// The selection that the last undo or redo put back. `None`: the step
    /// had no selection.
    pub restored_selection: Option<StepSelection>,
}

/// A message of `Session::stream_display_maps`.
#[derive(Debug)]
pub enum Streamed {
    /// Blocks of a raster layer, from `rows` rows of tiles of one face.
    Blocks {
        id: RasterId,
        blocks: Vec<LoadBlock>,
        rows: usize,
    },
    /// The end of a raster layer. An error stops its load.
    Loaded(RasterId, Result<(), StoreError>),
    /// The end of the stream, with the time of the read of the tiles.
    Done(TileTimes),
}

/// The number of tiles in one read of a stream, at most.
const STREAM_TILES: usize = 256;

/// A part of a stream from the thread that reads the file.
enum Chunk {
    /// The blobs of `rows` rows of tiles of raster `at`, and the time of
    /// their read.
    Blobs {
        at: usize,
        blobs: Vec<(TileKey, Vec<u8>)>,
        rows: usize,
        read: Duration,
    },
    /// The rock of a row of tiles of raster `at`.
    Rock { at: usize, blocks: Vec<LoadBlock> },
    /// The end of raster `at`. An error stops its read.
    End {
        at: usize,
        result: Result<(), StoreError>,
    },
}

/// Reads the blobs of the tiles of each raster, a few rows of tiles of
/// one face at a time, and sends them to `send`. Stops when `stop` is
/// true or the receiver is gone.
fn read_chunks(
    database: &Path,
    rasters: &[Raster],
    faces: [usize; FACES],
    stop: &AtomicBool,
    send: mpsc::SyncSender<Chunk>,
) {
    let reader = TileReader::open(database).map_err(|e| e.to_string());
    for (at, raster) in rasters.iter().enumerate() {
        let per_side = (raster.face_size as usize).div_ceil(vale_store::TILE_SIZE);
        let step = (STREAM_TILES / per_side).max(1);
        let read = || -> Result<bool, StoreError> {
            let reader = reader
                .as_ref()
                .map_err(|e| StoreError::Corrupt(e.clone()))?;
            for face in faces {
                for row in (0..per_side).step_by(step) {
                    if stop.load(Ordering::Relaxed) {
                        return Ok(false);
                    }
                    let started = Instant::now();
                    let end = (row + step).min(per_side);
                    let blobs = reader.read_rect(raster, face, 0..per_side, row..end)?;
                    let read = started.elapsed();
                    let rows = end - row;
                    if send
                        .send(Chunk::Blobs {
                            at,
                            blobs,
                            rows,
                            read,
                        })
                        .is_err()
                    {
                        return Ok(false);
                    }
                }
            }
            // A reduced heightmap has no rock.
            if raster.face_size > DISPLAY_CAP || reader.rock_tiles(raster.id)? == 0 {
                return Ok(true);
            }
            for face in faces {
                for row in 0..per_side {
                    if stop.load(Ordering::Relaxed) {
                        return Ok(false);
                    }
                    let mut blocks = Vec::new();
                    reader.load_rock_row(raster, face, row, |key, cells| {
                        let column = key.column as usize;
                        blocks.push(LoadBlock::Rock {
                            face,
                            column,
                            row,
                            cells,
                        });
                    })?;
                    if !blocks.is_empty() && send.send(Chunk::Rock { at, blocks }).is_err() {
                        return Ok(false);
                    }
                }
            }
            Ok(true)
        };
        let result = match read() {
            Ok(false) => return,
            Ok(true) => Ok(()),
            Err(e) => Err(e),
        };
        if send.send(Chunk::End { at, result }).is_err() {
            return;
        }
    }
}

/// The block of the heightmap of the picture of a raster layer that one
/// tile of the file gives, as `Session::load_display_map` makes it.
fn tile_block(raster: &Raster, key: TileKey, pixels: Vec<u16>) -> Option<LoadBlock> {
    let face_size = raster.face_size as usize;
    let (face, column, row) = (usize::from(key.face), key.column as usize, key.row as usize);
    if raster.face_size <= DISPLAY_CAP {
        return Some(LoadBlock::Tile {
            face,
            column,
            row,
            pixels,
        });
    }
    let reduced = reduced_face_size(raster.face_size, DISPLAY_CAP) as usize;
    let factor = face_size.div_ceil(reduced);
    let tile = vale_store::TILE_SIZE;
    let block = reduce_tile(
        Some(&pixels),
        raster.base,
        tile,
        face_size,
        factor,
        column,
        row,
    );
    block.map(|(rect, data)| LoadBlock::Rect { face, rect, data })
}

impl Session {
    /// Opens the project file and puts its project into the document. If no
    /// file is at the path, this makes the file from the document.
    pub fn open(path: &Path, doc: &mut Document) -> Result<Session, StoreError> {
        Session::open_at(path, path, None, None, doc)
    }

    /// Opens a project file in a folder that a sync service owns. The
    /// database is a working copy in `work_dir`. If no file is at the path,
    /// this makes the file from the document.
    pub fn open_copy(
        path: &Path,
        work_dir: &Path,
        files: &dyn Files,
        doc: &mut Document,
    ) -> Result<Session, StoreError> {
        let work = WorkCopy::open(path, work_dir, files, &ValeProject)?;
        let new = !work.path().exists();
        let database = work.path().to_path_buf();
        let mut session = Session::open_at(&database, path, Some(work), Some(files), doc)?;
        if new {
            session.mark_changed();
            session.write_back(files)?;
        }
        Ok(session)
    }

    /// Opens the database of the project file at `path`. Before a migration,
    /// the copy of the old file goes beside `path`, through `files` if the
    /// folder is in a sync service.
    fn open_at(
        database: &Path,
        path: &Path,
        mut work: Option<WorkCopy>,
        files: Option<&dyn Files>,
        doc: &mut Document,
    ) -> Result<Session, StoreError> {
        let file = if database.exists() {
            let mut backup = |database: &Path, version: u32| -> Result<(), StoreError> {
                let to = vale_store::backup_path(path, version);
                let mut copy = |dest: &Path| std::fs::copy(database, dest).map(drop);
                match files {
                    Some(files) => files.write(&to, &mut copy)?,
                    None => copy(&to)?,
                }
                Ok(())
            };
            let (file, project) = ProjectFile::open_with_backup(database, &mut backup)?;
            doc.set_project(project);
            file
        } else {
            if let Some(parent) = database.parent() {
                std::fs::create_dir_all(parent)?;
            }
            ProjectFile::create(database, &doc.project)?
        };
        // A layer with no style, as in an older file, gets the style of its
        // entry, with no undo step.
        let mut file = file;
        let defaults: Vec<_> = doc
            .changed_styles()
            .into_iter()
            .filter(|(id, _)| doc.layer(*id).is_some_and(|l| l.style.is_none()))
            .collect();
        if !defaults.is_empty() {
            file.set_styles(&defaults)?;
            doc.set_project(file.project().clone());
        }
        // The raster records take the colors of the styles. An older file
        // gets a style for each raster layer, and each map of an older file
        // gets a style for each layer, with no undo step. Its undo log goes,
        // because its steps have no colors in the styles and no styles in
        // the maps.
        let mut project = file.project().clone();
        load_raster_styles(&mut project);
        load_image_styles(&mut project);
        let migrated = raster_style::migrate(&mut project);
        let migrated = crate::map_styles::fill(&mut project) || migrated;
        if migrated || project != *file.project() {
            file.save_base(&project)?;
            doc.set_project(file.project().clone());
            if let Some(work) = &mut work {
                work.mark_changed(Instant::now());
            }
        }
        let thumbnail = vale_store::summary(database)?.thumbnail;
        Ok(Session {
            saving: None,
            stepping: None,
            in_flight: Vec::new(),
            unsaved: Vec::new(),
            saved: Arc::new(file.project().clone()),
            undo_bytes: file.undo_bytes(),
            undo_limit: file.undo_limit(),
            file: Arc::new(Mutex::new(file)),
            work,
            path: path.to_path_buf(),
            thumbnail_stale: thumbnail.is_none(),
            changed_at: None,
            held: false,
            clean: None,
            checks: 0,
            last_save: SaveStats::default(),
            saves: 0,
            last_restored: Vec::new(),
            step_selection: None,
            restored_selection: None,
        })
    }

    /// The path of the project file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The project file. The call waits for a save that runs.
    fn file(&self) -> MutexGuard<'_, ProjectFile> {
        self.file
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Waits for the save that runs, so that another connection to the
    /// database reads its changes.
    pub fn wait_for_save(&self) {
        drop(self.file());
    }

    /// Waits for the save that runs, and returns its error.
    #[tracing::instrument(name = "session.finish_save", skip_all)]
    fn finish_save(&mut self) -> Result<(), StoreError> {
        let Some(saving) = self.saving.take() else {
            return Ok(());
        };
        self.end_save(join_save(saving))
    }

    /// Takes the result of a save that ended.
    fn end_save(&mut self, result: SaveResult) -> Result<(), StoreError> {
        let in_flight = std::mem::take(&mut self.in_flight);
        if result.is_err() {
            // The next save writes the project and the tiles again.
            self.unsaved.extend(in_flight);
            self.reload_saved();
        }
        let bytes = self.file().undo_bytes();
        self.undo_bytes = bytes;
        self.last_save = result?;
        Ok(())
    }

    /// Takes the project of the file after a change of the file on this
    /// thread.
    fn reload_saved(&mut self) {
        let file = self.file();
        let (saved, bytes) = (Arc::new(file.project().clone()), file.undo_bytes());
        drop(file);
        (self.saved, self.undo_bytes) = (saved, bytes);
    }

    /// The path of the database: the working copy, or else the project
    /// file.
    pub fn database(&self) -> &Path {
        self.work.as_ref().map_or(&self.path, |work| work.path())
    }

    /// Closes the project file. The project file does not get the changes
    /// that the working copy holds.
    pub fn discard(mut self) {
        if let Some(work) = &mut self.work {
            work.forget();
        }
    }

    fn mark_changed(&mut self) {
        self.clean = None;
        if let Some(work) = &mut self.work {
            work.mark_changed(Instant::now());
        }
    }

    /// The project file that the working copy watches. `None`: the app
    /// edits the project file in place.
    pub fn watched_source(&self) -> Option<&Path> {
        self.work.as_ref().map(WorkCopy::source)
    }

    /// True if another program changed the project file after the working
    /// copy or the last write-back.
    pub fn source_changed(&self) -> bool {
        self.work.as_ref().is_some_and(WorkCopy::source_changed)
    }

    /// True if the project has a change that the project file does not
    /// hold.
    pub fn has_changes(&self) -> bool {
        self.waits() || self.work.as_ref().is_some_and(WorkCopy::is_dirty)
    }

    /// The time to the next write-back of the working copy. `None`: the
    /// copy has no change.
    pub fn write_back_in(&self, now: Instant) -> Option<Duration> {
        self.work.as_ref()?.due_in(now)
    }

    /// True if the working copy has a change that is due for a write-back.
    pub fn write_back_due(&self, now: Instant) -> bool {
        self.work.as_ref().is_some_and(|work| work.due(now))
    }

    /// Writes the working copy to the project file, if it has a change. If
    /// another device changed the project file, the copy goes to a new file
    /// beside it. That file is the project file from then on, and this
    /// returns `true`.
    pub fn write_back(&mut self, files: &dyn Files) -> Result<bool, StoreError> {
        self.wait_for_step();
        self.finish_save()?;
        let Some(work) = &mut self.work else {
            return Ok(false);
        };
        work.write_back(files, &ValeProject)?;
        let moved = work.source() != self.path;
        self.path = work.source().to_path_buf();
        Ok(moved)
    }

    /// Writes the picture of the globe for the list of projects, if the
    /// file changed after the last picture. `layers` gives the visible
    /// layers, from the bottom, for a picture of `thumbnail::SIZE` pixels.
    #[tracing::instrument(name = "session.save_thumbnail", skip_all)]
    pub fn save_thumbnail<'a>(
        &mut self,
        layers: impl FnOnce() -> Vec<thumbnail::Layer<'a>>,
        view: &GlobeView,
    ) -> Result<(), StoreError> {
        if !self.thumbnail_stale {
            return Ok(());
        }
        let picture = thumbnail::render(&layers(), view, thumbnail::SIZE);
        // The picture follows the save that runs, on its thread.
        if let Some(saving) = self.saving.take() {
            self.thumbnail_stale = false;
            self.mark_changed();
            let file = Arc::clone(&self.file);
            self.saving = Some(std::thread::spawn(move || {
                let stats = join_save(saving)?;
                let mut file = file
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                file.set_thumbnail(&picture)?;
                Ok(stats)
            }));
            return Ok(());
        }
        self.file().set_thumbnail(&picture)?;
        self.thumbnail_stale = false;
        self.mark_changed();
        Ok(())
    }

    /// Writes the snap targets of each layer of `project`, with no undo
    /// step.
    pub fn save_snap_targets(&mut self, project: &Project) -> Result<(), StoreError> {
        self.file().set_snap_targets(project)?;
        self.reload_saved();
        self.mark_changed();
        Ok(())
    }

    /// Writes the collapsed state of each collection with no undo step.
    pub fn save_collapsed_collections(&mut self, project: &Project) -> Result<(), StoreError> {
        self.file().set_collapsed_collections(project)?;
        self.reload_saved();
        self.mark_changed();
        Ok(())
    }

    /// The heightmap of each raster layer of the file, in the order of the
    /// project. A heightmap has the face size, the base level, the bands,
    /// and the tiles that the file holds.
    pub fn load_maps(&self) -> Result<Vec<(RasterId, Heightmap)>, StoreError> {
        let rasters = self.saved.rasters().iter();
        rasters
            .map(|raster| Ok((raster.id, self.load_map(raster)?)))
            .collect()
    }

    /// The heightmap of a raster layer with no tile: the face size, the
    /// base level, and the bands of the record.
    pub fn empty_map(raster: &Raster) -> Result<Heightmap, StoreError> {
        if raster.face_size > MAX_FACE_SIZE {
            return Err(StoreError::Corrupt(format!(
                "the face size of raster {} is {}",
                raster.id.0, raster.face_size
            )));
        }
        let mut map = Heightmap::new(raster.face_size as usize, raster.base);
        map.bands = bands_of(raster);
        map.load_rock(rock_of(raster)?);
        Ok(map)
    }

    /// One tile of a raster layer of the file. `None`: the file has no such
    /// tile.
    pub fn load_tile(
        &self,
        raster: RasterId,
        face: usize,
        column: usize,
        row: usize,
    ) -> Result<Option<Vec<u16>>, StoreError> {
        let key = TileKey {
            level: 0,
            face: face as u8,
            column: column as u32,
            row: row as u32,
        };
        self.file().load_tile(raster, key)
    }

    /// Writes tiles of an image as `(level, column, row, png)`, with no undo
    /// step.
    pub fn put_image_tiles(
        &mut self,
        id: ImageId,
        tiles: &[(u32, u32, u32, Vec<u8>)],
    ) -> Result<(), StoreError> {
        self.file().put_image_tiles(id, tiles)
    }

    /// The PNG of one tile of an image, or `None` if the file has no such
    /// tile.
    pub fn load_image_tile(
        &self,
        id: ImageId,
        level: u32,
        column: u32,
        row: u32,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        self.file().load_image_tile(id, level, column, row)
    }

    /// The heightmap of the picture of each raster layer of the file: the
    /// whole heightmap of a layer with a face of `DISPLAY_CAP` or less, or
    /// else the reduced heightmap.
    pub fn load_display_maps(&self) -> Result<Vec<(RasterId, Heightmap)>, StoreError> {
        let rasters = self.saved.rasters().iter();
        rasters
            .map(|raster| Ok((raster.id, self.load_display_map(raster)?)))
            .collect()
    }

    /// The heightmap of the picture of one raster layer of the file. A
    /// reduced heightmap comes from the tiles one by one, so the main memory
    /// does not hold the whole heightmap.
    pub fn load_display_map(&self, raster: &Raster) -> Result<Heightmap, StoreError> {
        let face_size = raster.face_size as usize;
        if raster.face_size <= DISPLAY_CAP {
            return self.load_map(raster);
        }
        let whole = Session::empty_map(raster)?;
        let reduced = reduced_face_size(raster.face_size, DISPLAY_CAP) as usize;
        let mut map = Heightmap::new(reduced, whole.base());
        map.bands = whole.bands;
        let factor = raster.face_size.div_ceil(reduced as u32) as usize;
        let tile = vale_store::TILE_SIZE;
        let base = map.base();
        let reduce = |key: vale_store::TileKey, pixels: Vec<u16>| {
            let (column, row) = (key.column as usize, key.row as usize);
            let block = reduce_tile(Some(&pixels), base, tile, face_size, factor, column, row);
            block.filter(|_| usize::from(key.face) < FACES)
        };
        self.file().map_tiles(raster, reduce, |key, block| {
            if let Some((rect, data)) = block {
                map.store_rect(usize::from(key.face), rect, &data);
            }
        })?;
        map.clear_changes();
        Ok(map)
    }

    /// The raster layers of the file as it is saved.
    pub fn rasters(&self) -> Vec<Raster> {
        self.saved.rasters().to_vec()
    }

    /// The heightmap of the picture of a raster layer with each texel at
    /// the base level, as `load_display_map` makes it before its tiles.
    pub fn empty_display_map(raster: &Raster) -> Result<Heightmap, StoreError> {
        let whole = Session::empty_map(raster)?;
        if raster.face_size <= DISPLAY_CAP {
            return Ok(whole);
        }
        let reduced = reduced_face_size(raster.face_size, DISPLAY_CAP) as usize;
        let mut map = Heightmap::new(reduced, whole.base());
        map.bands = whole.bands;
        Ok(map)
    }

    /// Reads the heightmaps of the pictures of raster layers from a
    /// database with a connection of its own, as `load_display_maps` makes
    /// them, and gives them to `sink` in blocks. The faces come in the
    /// order of `faces`. A thread reads a few hundred tiles at a time, so a
    /// save waits for one read at most, and the threads of the machine
    /// decode them while it reads the next ones. The stream ends when
    /// `stop` is true or `sink` returns false.
    pub fn stream_display_maps(
        database: &Path,
        rasters: &[Raster],
        faces: [usize; FACES],
        stop: &AtomicBool,
        sink: &mut dyn FnMut(Streamed) -> bool,
    ) {
        let started = Instant::now();
        let mut times = TileTimes::default();
        std::thread::scope(|scope| {
            let (send, chunks) = mpsc::sync_channel(2);
            scope.spawn(move || read_chunks(database, rasters, faces, stop, send));
            // A layer with an error takes no more blocks.
            let mut failed = vec![false; rasters.len()];
            // A return drops the receiver, and the thread of the read ends.
            for chunk in chunks {
                let msg = match chunk {
                    Chunk::Blobs { at, .. } | Chunk::Rock { at, .. } | Chunk::End { at, .. }
                        if failed[at] =>
                    {
                        continue;
                    }
                    Chunk::Rock { at, blocks } => Streamed::Blocks {
                        id: rasters[at].id,
                        blocks,
                        rows: 0,
                    },
                    Chunk::Blobs {
                        at,
                        blobs,
                        rows,
                        read,
                    } => {
                        times.read += read;
                        let raster = &rasters[at];
                        let block = |key, pixels| tile_block(raster, key, pixels);
                        match vale_store::decode_blobs(blobs, block, &mut times) {
                            Ok(tiles) => {
                                let blocks = tiles.into_iter().filter_map(|(_, b)| b).collect();
                                let id = raster.id;
                                Streamed::Blocks { id, blocks, rows }
                            }
                            Err(e) => {
                                failed[at] = true;
                                Streamed::Loaded(raster.id, Err(e))
                            }
                        }
                    }
                    Chunk::End { at, result } => Streamed::Loaded(rasters[at].id, result),
                };
                if !sink(msg) {
                    return;
                }
            }
            times.total = started.elapsed();
            sink(Streamed::Done(times));
        });
    }

    /// The heightmap of one raster layer of the file, with its rock.
    pub fn load_map(&self, raster: &Raster) -> Result<Heightmap, StoreError> {
        let mut map = self.load_heights(raster)?;
        let file = self.file();
        if file.rock_tiles(raster.id)? > 0 {
            let per_side = (raster.face_size as usize).div_ceil(vale_store::TILE_SIZE);
            for (face, row) in (0..FACES).flat_map(|f| (0..per_side).map(move |row| (f, row))) {
                file.load_rock_row(raster, face, row, |key, cells| {
                    map.load_rock_tile((face, key.column as usize, row), Some(&cells));
                })?;
            }
        }
        Ok(map)
    }

    /// The heightmap of one raster layer of the file with no rock cells, for
    /// a job that does not change the layer.
    pub fn load_heights(&self, raster: &Raster) -> Result<Heightmap, StoreError> {
        let mut map = Session::empty_map(raster)?;
        self.file().load_tiles(raster, |key, pixels| {
            map.load_tile(
                key.face as usize,
                key.column as usize,
                key.row as usize,
                &pixels,
            );
        })?;
        Ok(map)
    }

    /// The memory of the rock of a raster layer of the file, in bytes.
    pub fn rock_memory(&self, raster: &Raster) -> Result<u64, StoreError> {
        let Some(rock) = &raster.rock else {
            return Ok(0);
        };
        let tiles = self.file().rock_tiles(raster.id)?;
        Ok((tiles * RockMap::tile_len(rock.cell as usize)) as u64)
    }

    /// Reads the whole heightmap of a raster layer from a database with a
    /// connection of its own, one row of tiles at a time, so that another
    /// thread can call it. `None`: `stop` became true.
    pub fn read_map(
        database: &Path,
        raster: &Raster,
        stop: &AtomicBool,
    ) -> Result<Option<Heightmap>, StoreError> {
        Session::read_rows(database, raster, true, stop)
    }

    /// `read_map` with no rock cells, for a job that does not change the
    /// layer.
    pub fn read_heights(
        database: &Path,
        raster: &Raster,
        stop: &AtomicBool,
    ) -> Result<Option<Heightmap>, StoreError> {
        Session::read_rows(database, raster, false, stop)
    }

    fn read_rows(
        database: &Path,
        raster: &Raster,
        rock: bool,
        stop: &AtomicBool,
    ) -> Result<Option<Heightmap>, StoreError> {
        let reader = TileReader::open(database)?;
        let mut map = Session::empty_map(raster)?;
        let per_side = (raster.face_size as usize).div_ceil(vale_store::TILE_SIZE);
        for face in 0..FACES {
            for row in 0..per_side {
                if stop.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                reader.load_row(raster, face, row, |key, pixels| {
                    map.load_tile(face, key.column as usize, row, &pixels);
                })?;
                if rock {
                    reader.load_rock_row(raster, face, row, |key, cells| {
                        map.load_rock_tile((face, key.column as usize, row), Some(&cells));
                    })?;
                }
            }
        }
        Ok(Some(map))
    }

    /// Call this in each frame. It saves a change that is older than
    /// `SAVE_DELAY`. It returns the time to the save of a newer change.
    ///
    /// `maps` has the heightmap of each raster layer. A raster layer with no
    /// heightmap there keeps the tiles of the file. With `hold`, there is no
    /// save: a heightmap waits for texels of a stroke, or a control is held.
    /// The changes of one hold are one save, at the end of the hold.
    #[tracing::instrument(name = "session.tick", skip_all)]
    pub fn tick(
        &mut self,
        project: &mut Tracked,
        maps: &mut Maps,
        hold: bool,
        now: Instant,
    ) -> Result<Option<Duration>, StoreError> {
        // A change waits for the undo or the redo that runs.
        if self.stepping.is_some() {
            return Ok(Some(STEP_POLL));
        }
        // A save that ended gives its result.
        let ended = self.saving.as_ref().is_some_and(JoinHandle::is_finished);
        if ended || (self.saving.is_some() && self.free_file().is_some()) {
            self.finish_save()?;
        }
        let released = self.held && !hold;
        self.held = hold;
        if self.is_clean(project, maps) {
            self.changed_at = None;
            return Ok(None);
        }
        if !self.changed(project, maps) {
            self.clean = Some(project.revision());
            self.changed_at = None;
            return Ok(None);
        }
        let age = now.duration_since(*self.changed_at.get_or_insert(now));
        if hold {
            return Ok(Some(SAVE_DELAY));
        }
        if !released && age < SAVE_DELAY {
            return Ok(Some(SAVE_DELAY - age));
        }
        self.start_save(project, maps)?;
        Ok(None)
    }

    /// Sets the selection from before and from after the change that waits.
    /// The next undo step keeps it.
    pub fn set_step_selection(&mut self, before: StepSelection, after: StepSelection) {
        self.step_selection = Some((before, after));
    }

    /// Saves a change now, as one undo step.
    #[tracing::instrument(name = "session.flush", skip_all)]
    pub fn flush(&mut self, project: &mut Project, maps: &mut Maps) -> Result<(), StoreError> {
        self.start_save(project, maps)?;
        self.finish_save()
    }

    /// Starts the save of a change, as one undo step, on a thread of its
    /// own. The heightmaps keep their tiles in memory that the thread
    /// shares. Each later call that uses the file waits for the save.
    #[tracing::instrument(name = "session.start_save", skip_all)]
    pub fn start_save(&mut self, project: &mut Project, maps: &mut Maps) -> Result<(), StoreError> {
        self.changed_at = None;
        self.finish_save()?;
        if !tracing::info_span!("session.changed").in_scope(|| self.changed(project, maps)) {
            return Ok(());
        }
        let mut changes = Vec::new();
        let unsaved = std::mem::take(&mut self.unsaved);
        for (id, map) in maps.iter() {
            let Some(raster) = record(project, *id, map) else {
                continue;
            };
            // The file has no tile of a raster that is new to it.
            let stored = self.saved.raster(*id);
            let new = stored.is_none_or(|stored| stored.face_size != raster.face_size);
            let mut keys = SavedKeys {
                raster: *id,
                all: new,
                keys: Vec::new(),
                rock_all: new,
                rock: Vec::new(),
            };
            for old in unsaved.iter().filter(|old| old.raster == *id) {
                keys.all |= old.all;
                keys.keys.extend(&old.keys);
                keys.rock_all |= old.rock_all;
                keys.rock.extend(&old.rock);
            }
            let retry = !keys.keys.is_empty() || !keys.rock.is_empty();
            if keys.all || keys.rock_all || map.has_changes() || retry {
                let span = tracing::info_span!("session.tile_changes", put = tracing::field::Empty);
                let change = span.in_scope(|| {
                    let change = tile_changes(map, &keys);
                    tracing::Span::current().record("put", change.put.len());
                    change
                });
                changes.push(change);
            }
        }
        self.in_flight = changes.iter().map(SharedChanges::keys).collect();
        let saved = Arc::new(project.clone());
        self.saved = Arc::clone(&saved);
        let selection = self.step_selection.clone();
        let file = Arc::clone(&self.file);
        let (locked, wait) = mpsc::sync_channel(0);
        self.saving = Some(std::thread::spawn(move || {
            let mut file = file
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let _ = locked.send(());
            let changes: Vec<TileChanges> = changes.iter().map(SharedChanges::borrow).collect();
            let selection = selection.as_ref().map(|(b, a)| (b, a));
            file.save_step(&saved, &changes, selection)
        }));
        // A read of the file after this waits for the save.
        let _ = wait.recv();
        self.saves += 1;
        self.thumbnail_stale = true;
        self.mark_changed();
        for (id, map) in maps.iter_mut() {
            if record(project, *id, map).is_some() {
                map.clear_changes();
            }
        }
        Ok(())
    }

    /// The tile rows that the last save changed. The call waits for the
    /// save that runs. After a save that failed, they are the rows of the
    /// save before it.
    pub fn last_save(&mut self) -> SaveStats {
        let _ = self.finish_save();
        self.last_save
    }

    /// The count of the saves that changed the file.
    pub fn saves(&self) -> u64 {
        self.saves
    }

    /// The count of the checks of the project for a change.
    pub fn checks(&self) -> u64 {
        self.checks
    }

    /// True if the last check found no change, and the project and the
    /// heightmaps did not change after it.
    fn is_clean(&self, project: &Tracked, maps: &Maps) -> bool {
        self.clean == Some(project.revision())
            && maps.iter().all(|(id, map)| {
                let raster = project.raster(*id);
                let raster = raster.filter(|r| r.face_size as usize == map.face_size());
                raster.is_none_or(|r| !map.has_changes() && record_is_current(r, map))
            })
    }

    /// True if a save failed, and the file does not hold its tiles yet.
    pub fn has_unsaved(&self) -> bool {
        !self.unsaved.is_empty()
    }

    /// True if a change waits for its save.
    pub fn waits(&self) -> bool {
        self.changed_at.is_some()
    }

    /// True if the file has an edit to undo, or a change waits for its save.
    /// While a save runs, it is true. While an undo or a redo runs, it is
    /// false.
    pub fn can_undo(&self) -> bool {
        self.stepping.is_none()
            && (self.changed_at.is_some() || self.free_file().is_none_or(|file| file.can_undo()))
    }

    /// True if the file has an edit to redo. A change that waits for its
    /// save makes the redo steps invalid. While a save runs, it is false.
    pub fn can_redo(&self) -> bool {
        self.stepping.is_none()
            && self.changed_at.is_none()
            && self.free_file().is_some_and(|file| file.can_redo())
    }

    /// The project file. `None`: a save runs.
    fn free_file(&self) -> Option<MutexGuard<'_, ProjectFile>> {
        match self.file.try_lock() {
            Ok(file) => Some(file),
            Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }

    /// Puts back the project and the heightmaps from before the last edit.
    /// A change that waits for its save is saved first, so it is the edit.
    /// Returns `false` if the file has no edit to undo. No stroke must be
    /// open.
    ///
    /// A raster layer that the step brings back has no heightmap in `maps`.
    /// `load_map` gives it.
    #[tracing::instrument(name = "session.undo", skip_all)]
    pub fn undo(&mut self, doc: &mut Document, maps: &mut Maps) -> Result<bool, StoreError> {
        self.start_step(&mut doc.project, maps, false)?;
        self.finish_step(doc, maps, true).unwrap_or(Ok(false))
    }

    /// Puts back the edit that the last `undo` took away.
    #[tracing::instrument(name = "session.redo", skip_all)]
    pub fn redo(&mut self, doc: &mut Document, maps: &mut Maps) -> Result<bool, StoreError> {
        self.start_step(&mut doc.project, maps, true)?;
        self.finish_step(doc, maps, true).unwrap_or(Ok(false))
    }

    /// Starts an undo, or with `redo`, a redo, on a thread of its own.
    /// A change that waits for its save is saved first, so it is the edit.
    /// The step waits for the save that runs. `finish_step` puts the result
    /// into the document. While the step runs, a second call does nothing.
    pub fn start_step(
        &mut self,
        project: &mut Project,
        maps: &mut Maps,
        redo: bool,
    ) -> Result<(), StoreError> {
        if self.stepping.is_some() {
            return Ok(());
        }
        // A change after the save that runs waits for that save.
        let running = self.saving.as_ref().is_some_and(|s| !s.is_finished());
        if !running || self.changed(project, maps) {
            self.start_save(project, maps)?;
        }
        self.mark_changed();
        let saving = self.saving.take();
        let file = Arc::clone(&self.file);
        let thread = std::thread::spawn(move || {
            let save = saving.map(join_save);
            if save.as_ref().is_some_and(Result::is_err) {
                return (save, Ok(None));
            }
            let mut file = file
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let step = if redo { file.redo() } else { file.undo() };
            (save, step)
        });
        self.stepping = Some(Stepping {
            redo,
            thread: Some(thread),
            result: None,
        });
        Ok(())
    }

    /// `Some(true)` while a redo runs, and `Some(false)` while an undo runs.
    pub fn stepping(&self) -> Option<bool> {
        self.stepping.as_ref().map(|s| s.redo)
    }

    /// Waits for the undo or the redo that runs. The next `finish_step`
    /// gives its result.
    fn wait_for_step(&mut self) {
        if let Some(stepping) = &mut self.stepping
            && let Some(thread) = stepping.thread.take()
        {
            stepping.result = Some(thread.join().unwrap_or_else(|_| {
                let stopped = StoreError::Corrupt("the undo stopped".to_string());
                (None, Err(stopped))
            }));
        }
    }

    /// Puts the result of the undo or the redo into the document and the
    /// heightmaps. Without `wait`, a step that runs gives `None`. `None`:
    /// no step ended. `Some(false)`: the log had no step.
    pub fn finish_step(
        &mut self,
        doc: &mut Document,
        maps: &mut Maps,
        wait: bool,
    ) -> Option<Result<bool, StoreError>> {
        let ended = self.stepping.as_ref()?.thread.as_ref();
        if !wait && ended.is_some_and(|thread| !thread.is_finished()) {
            return None;
        }
        self.wait_for_step();
        let (save, step) = self.stepping.take()?.result?;
        self.last_restored.clear();
        self.restored_selection = None;
        let result = save.map_or(Ok(()), |save| self.end_save(save));
        Some(result.and(step).and_then(|restored| match restored {
            Some(restored) => self.apply(restored, doc, maps).map(|()| true),
            None => Ok(false),
        }))
    }

    /// Puts the project of the file into the document, and the record and
    /// the restored tiles of each raster into its heightmap.
    #[tracing::instrument(name = "session.apply", skip_all)]
    fn apply(
        &mut self,
        restored: Restored,
        doc: &mut Document,
        maps: &mut Maps,
    ) -> Result<(), StoreError> {
        self.restored_selection = restored.selection;
        self.reload_saved();
        doc.set_project((*self.saved).clone());
        load_raster_styles(&mut doc.project);
        load_image_styles(&mut doc.project);
        crate::map_styles::fill(&mut doc.project);
        let project = &doc.project;
        for (id, map) in maps.iter_mut() {
            if let Some(raster) = record(project, *id, map) {
                load_record(map, raster);
            }
        }
        for (id, key, blob) in restored.rock {
            let Some((_, map)) = maps.iter_mut().find(|(of, _)| *of == id) else {
                continue;
            };
            let raster = project.raster(id);
            if raster.is_some_and(|r| r.face_size as usize != map.face_size()) {
                continue;
            }
            // A raster that the step took away leaves no rock, and neither
            // does one with the rock layers off after the step.
            let cells = match (blob, raster.and_then(|r| r.rock.as_ref())) {
                (Some(blob), Some(rock)) => Some(vale_store::rock_tile::decode(&blob, rock)?),
                _ => None,
            };
            let at = (key.face as usize, key.column as usize, key.row as usize);
            map.load_rock_tile(at, cells.as_deref());
        }
        self.last_restored.clear();
        for ((id, key), pixels) in restored.tiles.into_iter().zip(restored.pixels) {
            let Some(at) = maps.iter().position(|(of, _)| *of == id) else {
                self.last_restored.push((id, key));
                continue;
            };
            let map = &mut maps[at].1;
            let (face, column, row) = (key.face as usize, key.column as usize, key.row as usize);
            let side = map.face_size().div_ceil(map.tile_size());
            if face >= FACES || column >= side || row >= side {
                continue;
            }
            // A raster that the step took away leaves no tile in its
            // heightmap.
            let pixels = match project.raster(id) {
                Some(raster) if raster.face_size as usize != map.face_size() => continue,
                Some(_) => pixels,
                None => None,
            };
            match pixels {
                Some(pixels) => map.load_tile(face, column, row, &pixels),
                None => map.clear_tile(face, column, row),
            }
        }
        Ok(())
    }

    /// The size of the undo log of the file, in bytes.
    pub fn undo_bytes(&self) -> u64 {
        self.undo_bytes
    }

    /// The limit of the size of the undo log of the file, in bytes.
    pub fn undo_limit(&self) -> u64 {
        self.undo_limit
    }

    /// Sets the limit of the size of the undo log of the file, in bytes.
    pub fn set_undo_limit(&mut self, bytes: u64) {
        self.undo_limit = bytes;
        self.file().set_undo_limit(bytes);
    }

    /// The size of the undo step of a change to each tile of a raster that
    /// the file holds, in bytes.
    pub fn raster_tile_bytes(&self, id: RasterId) -> Result<u64, StoreError> {
        self.file().raster_tile_bytes(id)
    }

    /// The size of the undo step of a change to all the rock of a raster
    /// that the file holds, in bytes.
    pub fn rock_tile_bytes(&self, id: RasterId) -> Result<u64, StoreError> {
        self.file().rock_tile_bytes(id)
    }

    /// Updates the record of each raster from its heightmap, the style of
    /// each raster layer from its record, and the styles of the maps. Each
    /// saved state has a style for each layer in each map with no map style
    /// and in each map style. Returns `true`
    /// if the file does not hold the project or a heightmap.
    fn changed(&mut self, project: &mut Project, maps: &Maps) -> bool {
        self.checks += 1;
        let mut painted = false;
        for (id, map) in maps {
            let raster = project.raster_mut(*id);
            let Some(raster) = raster.filter(|r| r.face_size as usize == map.face_size()) else {
                continue;
            };
            sync_record(raster, map);
            painted |= map.has_changes();
        }
        // A change of the colors and the change of the style are one save.
        store_raster_styles(project);
        store_image_styles(project);
        crate::map_styles::fill(project);
        painted || !self.unsaved.is_empty() || project != &*self.saved
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.wait_for_step();
        let _ = self.finish_save();
    }
}

/// The heightmap of each raster layer that a save writes.
pub type Maps<'a> = [(RasterId, &'a mut Heightmap)];

/// The record of a heightmap in the project. `None`: the project has no
/// raster with this ID, or the raster has another face size. A save then
/// does not write the heightmap.
/// The texels of a tile of a detail map, or the error of its read.
pub type DetailResult = Result<Vec<Vec<u16>>, StoreError>;

/// A thread that reads the tiles of the detail maps of the map frames from
/// a database, with a connection of its own. Each read is short, so a save
/// waits for one read at most.
pub struct DetailReader {
    database: PathBuf,
    jobs: mpsc::Sender<(Raster, DetailRequest)>,
    done: mpsc::Receiver<(DetailRequest, DetailResult)>,
    /// The requests that wait for the thread. The thread skips a request
    /// that is not in this list.
    wanted: Arc<Mutex<Vec<DetailRequest>>>,
}

impl DetailReader {
    pub fn new(database: &Path) -> DetailReader {
        let (jobs, inbox) = mpsc::channel::<(Raster, DetailRequest)>();
        let (send, done) = mpsc::channel();
        let wanted = Arc::new(Mutex::new(Vec::new()));
        let list = Arc::clone(&wanted);
        let path = database.to_path_buf();
        std::thread::spawn(move || {
            let reader = TileReader::open(&path);
            for (raster, req) in inbox {
                let lock = list
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if !lock.contains(&req) {
                    continue;
                }
                drop(lock);
                let result = match &reader {
                    Ok(reader) => read_detail(reader, &raster, &req),
                    Err(e) => Err(StoreError::Corrupt(format!("cannot read the file: {e}"))),
                };
                if send.send((req, result)).is_err() {
                    return;
                }
            }
        });
        DetailReader {
            database: database.to_path_buf(),
            jobs,
            done,
            wanted,
        }
    }

    /// The database that the thread reads.
    pub fn database(&self) -> &Path {
        &self.database
    }

    fn wanted(&self) -> std::sync::MutexGuard<'_, Vec<DetailRequest>> {
        self.wanted
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The requests that wait for the thread.
    pub fn pending(&self) -> Vec<DetailRequest> {
        self.wanted().clone()
    }

    /// Keeps only the waiting requests that `keep` returns `true` for. The
    /// thread skips the others.
    pub fn retain(&self, keep: impl FnMut(&DetailRequest) -> bool) {
        self.wanted().retain(keep);
    }

    /// Asks the thread for the tile of a request of a raster layer.
    pub fn send(&self, raster: Raster, req: DetailRequest) {
        self.wanted().push(req);
        if self.jobs.send((raster, req)).is_err() {
            self.wanted().retain(|r| *r != req);
        }
    }

    /// The next tile that the thread read. With `wait`, the call waits for
    /// a tile while a request waits. `None`: no tile is there.
    pub fn next(&self, wait: bool) -> Option<(DetailRequest, DetailResult)> {
        let got = if wait && !self.wanted().is_empty() {
            self.done.recv().ok()
        } else {
            self.done.try_recv().ok()
        };
        if let Some((req, _)) = &got {
            self.wanted().retain(|r| r != req);
        }
        got
    }
}

/// Reads the tiles of the whole heightmap under a tile of a detail map, and
/// makes the texels of the tile from them.
fn read_detail(reader: &TileReader, raster: &Raster, req: &DetailRequest) -> DetailResult {
    if raster.face_size != req.full_face_size {
        return Err(StoreError::Corrupt(format!(
            "the face size of raster {} changed",
            raster.id.0
        )));
    }
    let mut map = Session::empty_map(raster)?;
    let (columns, rows) = req.source_tiles(vale_store::TILE_SIZE);
    reader.load_rect(raster, req.face, columns, rows, |key, pixels| {
        let (column, row) = (key.column as usize, key.row as usize);
        map.load_tile(key.face as usize, column, row, &pixels);
    })?;
    Ok(detail::detail_tile(&map, req))
}

fn record<'a>(project: &'a Project, id: RasterId, map: &Heightmap) -> Option<&'a Raster> {
    let raster = project.raster(id);
    raster.filter(|raster| raster.face_size as usize == map.face_size())
}

/// The stops and the band colors of a raster record.
fn stops_of(raster: &Raster) -> (Vec<Stop>, &[vale_terrain::Rgb]) {
    let stop = |s: &vale_store::Stop| Stop {
        value: s.value,
        line: StopLine {
            on: s.line.on,
            weight: s.line.weight,
            color: s.line.color,
            darker: s.line.darker,
            darken: s.line.darken,
        },
    };
    (raster.stops.iter().map(stop).collect(), &raster.colors)
}

/// The bands of a raster record, or `None` if its stops or colors break a
/// rule of `Bands::from_range_parts`.
fn record_bands(raster: &Raster) -> Option<Bands> {
    let (min, max) = (raster.value_min, raster.value_max);
    let sea = crate::ui::is_height(raster);
    let (stops, colors) = stops_of(raster);
    Bands::from_range_parts(min, max, sea, &stops, colors).map(|b| b.with_names(&raster.names))
}

/// The bands of a raster record. A record with no stops gets the stops that
/// a new raster of its range has. A record with an empty range gets the
/// bands of a height in meters.
pub fn bands_of(raster: &Raster) -> Bands {
    let (min, max) = (raster.value_min, raster.value_max);
    let sea = crate::ui::is_height(raster);
    record_bands(raster)
        .or_else(|| Bands::with_range(min, max, sea))
        .unwrap_or_default()
}

/// The rock layers of a raster record, with untouched cells. `None`: they are
/// off.
fn rock_of(raster: &Raster) -> Result<Option<RockMap>, StoreError> {
    let Some(rock) = &raster.rock else {
        return Ok(None);
    };
    let layer = |l: &vale_store::RockLayer| RockLayer {
        thickness: l.thickness,
        hardness: l.hardness,
    };
    let list = |list: &vale_store::RockList| {
        let variation = Variation {
            seed: list.seed,
            strength: list.variation,
        };
        let layers = list.layers.iter().map(layer).collect();
        Some((list.number, RockList::new(layers, variation)?))
    };
    let lists = rock.lists.iter().map(list).collect::<Option<_>>();
    let (n, cell) = (raster.face_size as usize, rock.cell as usize);
    lists
        .and_then(|lists| RockMap::with_lists(n, cell, rock.current, lists))
        .map(Some)
        .ok_or_else(|| StoreError::Corrupt(format!("the rock of raster {} is wrong", raster.id.0)))
}

/// The rock of a heightmap for its raster record.
fn rock_record(rock: &RockMap) -> RasterRock {
    let layer = |l: &RockLayer| vale_store::RockLayer {
        thickness: l.thickness,
        hardness: l.hardness,
    };
    let list = |(&number, list): (&u8, &RockList)| vale_store::RockList {
        number,
        seed: list.variation().seed,
        variation: list.variation().strength,
        layers: list.layers().iter().map(layer).collect(),
    };
    RasterRock {
        cell: rock.cell_size() as u32,
        current: rock.current(),
        lists: rock.lists().iter().map(list).collect(),
    }
}

/// True if the record and the heightmap have the same rock lists and the same
/// size of a rock cell, or if both have the rock layers off. A reduced
/// heightmap has no rock, so it agrees with each record.
fn same_rock(raster: &Raster, map: &Heightmap) -> bool {
    if raster.face_size as usize != map.face_size() {
        return true;
    }
    match (&raster.rock, map.rock()) {
        (None, None) => true,
        (Some(record), Some(rock)) => {
            let same_layer = |(a, b): (&vale_store::RockLayer, &RockLayer)| {
                a.thickness == b.thickness && a.hardness == b.hardness
            };
            let same_list = |list: &vale_store::RockList| {
                rock.lists().get(&list.number).is_some_and(|other| {
                    let (layers, variation) = (other.layers(), other.variation());
                    (list.seed, list.variation) == (variation.seed, variation.strength)
                        && list.layers.len() == layers.len()
                        && list.layers.iter().zip(layers).all(same_layer)
                })
            };
            (record.cell as usize, record.current) == (rock.cell_size(), rock.current())
                && record.lists.len() == rock.lists().len()
                && record.lists.iter().all(same_list)
        }
        _ => false,
    }
}

/// Puts the base level, the rock lists, the size of a rock cell, and the color
/// stops of a raster record into the heightmap. A new size leaves all the rock
/// untouched. The call makes no change for a save.
fn load_record(map: &mut Heightmap, raster: &Raster) {
    if !same_rock(raster, map)
        && let Ok(rock) = rock_of(raster)
    {
        map.load_rock_header(rock.as_ref());
    }
    map.load_base(raster.base);
    if let Some(bands) = record_bands(raster) {
        map.bands = bands;
    }
}

/// Puts the base level, the value range, the color stops, the band colors, and
/// the rock lists with the size of a rock cell of a heightmap into its raster
/// record. The unit, the opacity, and the face size of the record stay.
pub fn sync_record(raster: &mut Raster, map: &Heightmap) {
    if !same_rock(raster, map) {
        raster.rock = map.rock().map(rock_record);
    }
    raster.value_min = map.bands.min();
    raster.value_max = map.bands.max();
    raster.base = map.base();
    if !same_stops(&raster.stops, map.bands.stops()) {
        raster.stops = record_stops(map.bands.stops());
    }
    if raster.colors != map.bands.colors() {
        raster.colors = map.bands.colors().to_vec();
    }
    if raster.names != map.bands.names() {
        raster.names = map.bands.names().to_vec();
    }
}

/// True if `sync_record` does not change the record.
pub fn record_is_current(raster: &Raster, map: &Heightmap) -> bool {
    raster.value_min == map.bands.min()
        && raster.value_max == map.bands.max()
        && raster.base == map.base()
        && same_rock(raster, map)
        && same_stops(&raster.stops, map.bands.stops())
        && raster.colors == map.bands.colors()
        && raster.names == map.bands.names()
}

fn same_stops(record: &[vale_store::Stop], stops: &[Stop]) -> bool {
    record.len() == stops.len()
        && record.iter().zip(stops).all(|(a, b)| {
            a.value == b.value
                && a.line.on == b.line.on
                && a.line.weight == b.line.weight
                && a.line.color == b.line.color
                && a.line.darker == b.line.darker
                && a.line.darken == b.line.darken
        })
}

/// Puts the stops, the band colors, and the band names of `bands` into a
/// raster record.
pub fn put_bands(raster: &mut Raster, bands: &Bands) {
    raster.stops = record_stops(bands.stops());
    raster.colors = bands.colors().to_vec();
    raster.names = bands.names().to_vec();
}

/// The stops of a raster record for these stops of bands.
pub(crate) fn record_stops(stops: &[Stop]) -> Vec<vale_store::Stop> {
    let stop = |s: &Stop| vale_store::Stop {
        value: s.value,
        line: vale_store::StopLine {
            on: s.line.on,
            weight: s.line.weight,
            color: s.line.color,
            darker: s.line.darker,
            darken: s.line.darken,
        },
    };
    stops.iter().map(stop).collect()
}

/// The tiles of one raster that a save writes, in memory that the heightmap
/// shares.
struct SharedChanges {
    raster: RasterId,
    all: bool,
    put: Vec<(TileKey, Arc<[u16]>)>,
    delete: Vec<TileKey>,
    rock_all: bool,
    rock: Vec<TileKey>,
    /// Reads a tile of the rock.
    read_rock: Box<dyn Fn(TileKey) -> Option<Vec<u8>> + Send + Sync>,
}

impl SharedChanges {
    /// The keys of the tiles, for a retry.
    fn keys(&self) -> SavedKeys {
        let put = self.put.iter().map(|(key, _)| *key);
        SavedKeys {
            raster: self.raster,
            all: self.all,
            keys: put.chain(self.delete.iter().copied()).collect(),
            rock_all: self.rock_all,
            rock: self.rock.clone(),
        }
    }

    fn borrow(&self) -> TileChanges<'_> {
        TileChanges {
            raster: self.raster,
            all: self.all,
            put: self
                .put
                .iter()
                .map(|(key, pixels)| (*key, &pixels[..]))
                .collect(),
            delete: self.delete.clone(),
            rock: (self.rock_all || !self.rock.is_empty()).then(|| vale_store::RockChanges {
                all: self.rock_all,
                keys: self.rock.clone(),
                read: &*self.read_rock,
            }),
        }
    }
}

/// The tiles of the heightmap that the file does not hold, with the tiles of
/// `retry`. With `all`, they are all the tiles. The same applies to the rock.
fn tile_changes(map: &Heightmap, retry: &SavedKeys) -> SharedChanges {
    assert_eq!(map.tile_size(), vale_store::TILE_SIZE, "the tile size");
    let all = retry.all || map.changed_all();
    let indexes: Vec<usize> = if all {
        map.allocated().collect()
    } else {
        let side = map.face_size().div_ceil(map.tile_size());
        let index = |key: &TileKey| {
            let (face, column, row) = (key.face as usize, key.column as usize, key.row as usize);
            (face < FACES && column < side && row < side)
                .then_some((face * side + row) * side + column)
        };
        let mut indexes: Vec<usize> = map
            .changed()
            .chain(retry.keys.iter().filter_map(index))
            .collect();
        indexes.sort_unstable();
        indexes.dedup();
        indexes
    };
    let rock_all = retry.rock_all;
    let tiles = if rock_all {
        map.rock().map_or_else(Vec::new, RockMap::tiles)
    } else {
        map.changed_rock()
    };
    let key = |(face, column, row): (usize, usize, usize)| TileKey {
        level: 0,
        face: face as u8,
        column: column as u32,
        row: row as u32,
    };
    let mut rock: Vec<TileKey> = tiles.into_iter().map(key).collect();
    rock.extend(&retry.rock);
    rock.sort_unstable();
    rock.dedup();
    let cells = map.rock().cloned();
    let mut changes = SharedChanges {
        raster: retry.raster,
        all,
        put: Vec::new(),
        delete: Vec::new(),
        rock_all,
        rock,
        read_rock: Box::new(move |key| {
            let (face, column, row) = (key.face as usize, key.column as usize, key.row as usize);
            cells.as_ref()?.tile_bytes(face, column, row)
        }),
    };
    for index in indexes {
        let key = key(map.tile_key(index));
        match map.shared_tile(index) {
            Some(pixels) => changes.put.push((key, pixels)),
            None => changes.delete.push(key),
        }
    }
    changes
}
