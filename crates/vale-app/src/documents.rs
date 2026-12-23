//! The projects folder for the Files app of Android. The Java class
//! `FilesProvider` calls these functions. A document is one file of the
//! folder, and its ID is the name of the file.
//!
//! Only the worlds, the log, and the traces are documents. Each function
//! refuses an ID that is not the name of such a file, so an ID cannot reach
//! another folder.

use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::UNIX_EPOCH;

use vale_shell::files::real_path;

use crate::files::{SystemEvents, clear_dir};
use crate::log_file;
use crate::session::EXTENSION;
use crate::trace;

/// The project files that this process has open.
static OPEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Marks a project file as open until the drop. `Session` holds it.
pub struct OpenMark(PathBuf);

impl OpenMark {
    /// The call waits for a rename, a delete, or a write of a document.
    pub fn new(path: &Path) -> OpenMark {
        let mut open = lock(&OPEN);
        let path = real_path(path);
        open.push(path.clone());
        OpenMark(path)
    }
}

impl Drop for OpenMark {
    fn drop(&mut self) {
        let mut open = lock(&OPEN);
        if let Some(at) = open.iter().position(|path| *path == self.0) {
            open.swap_remove(at);
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    World { open: bool },
    Log,
    Trace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub kind: Kind,
    pub size: u64,
    /// The time of the last change, in milliseconds from the start of 1970.
    pub modified: u64,
}

pub struct Documents {
    dir: PathBuf,
    /// The folder of the files that another app writes or reads now. It is
    /// on the disk of `dir`, so a rename moves a file between the two.
    staging: PathBuf,
    /// The names of the new documents that have no file yet.
    pending: Mutex<Vec<String>>,
    /// The count of the staging files.
    count: AtomicU64,
    events: Mutex<Option<SystemEvents>>,
}

fn refused(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, text)
}

fn not_found(id: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, format!("no document {id:?}"))
}

/// The kind of the document with this name. `None`: the name is not the name
/// of a document.
fn kind(name: &str) -> Option<Kind> {
    let mut parts = Path::new(name).components();
    let plain = matches!(parts.next(), Some(Component::Normal(part)) if part == name);
    if !plain || parts.next().is_some() || name.starts_with('.') || name.contains(['\0', '\\']) {
        return None;
    }
    if name == log_file::FILE_NAME {
        Some(Kind::Log)
    } else if trace::file_time(name).is_some() {
        Some(Kind::Trace)
    } else if Path::new(name).extension().is_some_and(|e| e == EXTENSION) {
        Some(Kind::World { open: false })
    } else {
        None
    }
}

fn journal(path: &Path) -> PathBuf {
    let mut journal = path.as_os_str().to_owned();
    journal.push("-journal");
    journal.into()
}

impl Documents {
    /// The documents of `dir`. `staging` is a private folder on the same
    /// disk. The call removes the files that an earlier run left in it.
    pub fn new(dir: PathBuf, staging: PathBuf) -> io::Result<Documents> {
        std::fs::create_dir_all(&dir)?;
        std::fs::create_dir_all(&staging)?;
        clear_dir(&staging);
        Ok(Documents {
            dir,
            staging,
            pending: Mutex::default(),
            count: AtomicU64::new(0),
            events: Mutex::default(),
        })
    }

    /// Sets the events of the app, which then learns of each change.
    pub fn set_events(&self, events: SystemEvents) {
        *lock(&self.events) = Some(events);
    }

    fn changed(&self) {
        if let Some(events) = &*lock(&self.events) {
            events.change_projects();
        }
    }

    /// The path and the state of a document that has a file.
    fn file(&self, id: &str) -> io::Result<(PathBuf, Document)> {
        let mut kind = kind(id).ok_or_else(|| not_found(id))?;
        let path = self.dir.join(id);
        // A symbolic link can point out of the folder.
        let meta = std::fs::symlink_metadata(&path)?;
        if !meta.is_file() {
            return Err(not_found(id));
        }
        if let Kind::World { open } = &mut kind {
            *open = lock(&OPEN).contains(&real_path(&path));
        }
        let modified = meta.modified().ok();
        let modified = modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
        let document = Document {
            kind,
            size: meta.len(),
            modified: modified.map_or(0, |time| time.as_millis() as u64),
        };
        Ok((path, document))
    }

    /// The path of a world for a change.
    fn world(&self, id: &str) -> io::Result<PathBuf> {
        match self.file(id)? {
            (
                path,
                Document {
                    kind: Kind::World { .. },
                    ..
                },
            ) => Ok(path),
            _ => Err(refused("only a world can change")),
        }
    }

    /// Runs a change of a world that is not open. The world cannot open
    /// before the change ends.
    fn closed<T>(path: &Path, change: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        let open = lock(&OPEN);
        if open.contains(&real_path(path)) {
            return Err(refused("the world is open in Vale"));
        }
        change()
    }

    /// The IDs of the documents.
    pub fn list(&self) -> io::Result<Vec<String>> {
        let names = std::fs::read_dir(&self.dir)?
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok());
        let mut names: Vec<String> = names.filter(|name| self.file(name).is_ok()).collect();
        names.sort();
        Ok(names)
    }

    pub fn find(&self, id: &str) -> io::Result<Document> {
        if lock(&self.pending).iter().any(|name| name == id) {
            return Ok(Document {
                kind: Kind::World { open: false },
                size: 0,
                modified: 0,
            });
        }
        Ok(self.file(id)?.1)
    }

    /// `stem` as the name of a new world, with a number if a document has
    /// the name.
    fn free_name(&self, stem: &str, pending: &[String]) -> String {
        let mut name = format!("{stem}.{EXTENSION}");
        let mut number = 2;
        while pending.contains(&name) || self.dir.join(&name).symlink_metadata().is_ok() {
            name = format!("{stem} {number}.{EXTENSION}");
            number += 1;
        }
        name
    }

    /// Makes a world with no content, and returns its ID. The world has a
    /// file after its first write.
    pub fn create(&self, name: &str) -> io::Result<String> {
        let stem = world_stem(name).ok_or_else(|| refused("only a .gpkg file can be here"))?;
        let mut pending = lock(&self.pending);
        let id = self.free_name(stem, &pending);
        pending.push(id.clone());
        Ok(id)
    }

    /// Gives the file of a world a new name, and returns the new ID. The
    /// name of the world in the file stays.
    pub fn rename(&self, id: &str, name: &str) -> io::Result<String> {
        let from = self.world(id)?;
        let name = name.trim();
        let stem = world_stem(name).unwrap_or(name);
        let new = format!("{stem}.{EXTENSION}");
        if kind(&new).is_none() {
            return Err(refused("the name is not a file name"));
        }
        if new == id {
            return Ok(new);
        }
        let pending = lock(&self.pending);
        let new = self.free_name(stem, &pending);
        let to = self.dir.join(&new);
        Documents::closed(&from, || {
            // The journal of a save that did not end belongs to the file.
            // The next open needs both.
            if journal(&from).exists() {
                vale_store::settle(&from).map_err(io::Error::other)?;
            }
            std::fs::rename(&from, &to)
        })?;
        drop(pending);
        self.changed();
        Ok(new)
    }

    pub fn delete(&self, id: &str) -> io::Result<()> {
        let mut pending = lock(&self.pending);
        if let Some(at) = pending.iter().position(|name| name == id) {
            pending.swap_remove(at);
            return Ok(());
        }
        drop(pending);
        let path = self.world(id)?;
        Documents::closed(&path, || {
            crate::projects::delete(&path).map_err(io::Error::other)
        })?;
        self.changed();
        Ok(())
    }

    fn staging_file(&self) -> PathBuf {
        let number = self.count.fetch_add(1, Ordering::Relaxed);
        self.staging.join(format!("{number}.{EXTENSION}"))
    }

    /// Copies the last saved state of a world to a new staging file.
    fn copy_out(&self, path: &Path) -> io::Result<PathBuf> {
        let copy = self.staging_file();
        let result = vale_store::snapshot(path, &copy).or_else(|_| {
            // A file that is not a database has no save to wait for.
            Documents::closed(path, || std::fs::copy(path, &copy).map(drop))
        });
        if result.is_err() {
            let _ = std::fs::remove_file(&copy);
        }
        result.map(|()| copy)
    }

    /// A copy of a document for a read. The app writes the document while
    /// another app reads it. The caller removes the copy after it opens it.
    pub fn read(&self, id: &str) -> io::Result<PathBuf> {
        let (path, document) = self.file(id)?;
        if matches!(document.kind, Kind::World { .. }) {
            return self.copy_out(&path);
        }
        let copy = self.staging_file();
        std::fs::copy(path, &copy)?;
        Ok(copy)
    }

    /// The staging file for a write of a world. `keep`: the file has the
    /// content of the world. `end_write` ends the write.
    pub fn start_write(&self, id: &str, keep: bool) -> io::Result<PathBuf> {
        if !lock(&self.pending).iter().any(|name| name == id) {
            let path = self.world(id)?;
            Documents::closed(&path, || Ok(()))?;
            if keep {
                return self.copy_out(&path);
            }
        }
        let staging = self.staging_file();
        File::create_new(&staging)?;
        Ok(staging)
    }

    /// Puts the staging file of a write in the projects folder. If the world
    /// opened during the write, or if the file is not a whole world, the
    /// world stays and the file gets a new name. `complete` is false after a
    /// write that failed, and the call then removes the file.
    pub fn end_write(&self, id: &str, staging: &Path, complete: bool) -> io::Result<()> {
        let result = self.put(id, staging, complete);
        if !complete || result.is_err() {
            let _ = std::fs::remove_file(staging);
        }
        lock(&self.pending).retain(|name| name != id);
        result?;
        self.changed();
        Ok(())
    }

    fn put(&self, id: &str, staging: &Path, complete: bool) -> io::Result<()> {
        if !complete {
            return Ok(());
        }
        let stem = world_stem(id).ok_or_else(|| not_found(id))?;
        File::open(staging)?.sync_all()?;
        let pending = lock(&self.pending);
        let open = lock(&OPEN);
        let mut to = self.dir.join(id);
        let replace = !open.contains(&real_path(&to)) && vale_store::settle(staging).is_ok();
        if to.exists() && !replace {
            to = self.dir.join(self.free_name(stem, &pending));
        }
        // The journal of the old file does not fit the new file. The old file
        // is whole without it after `settle`.
        if journal(&to).exists() {
            let _ = vale_store::settle(&to);
            match std::fs::remove_file(journal(&to)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        std::fs::rename(staging, &to)
    }
}

/// The name of a world file with no extension. `None`: the name is not the
/// name of a world file.
fn world_stem(name: &str) -> Option<&str> {
    let (stem, extension) = name.rsplit_once('.')?;
    let world = extension.eq_ignore_ascii_case(EXTENSION);
    let valid = kind(&format!("{stem}.{EXTENSION}")).is_some();
    (world && valid).then_some(stem)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document as World;
    use crate::session::Session;

    const LOG: &str = log_file::FILE_NAME;
    const TRACE: &str = "vale-trace-12.json";

    /// The private folder of the app, with a world, the log, a trace, and
    /// state of the app.
    fn app() -> (tempfile::TempDir, Documents) {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("Projects");
        std::fs::create_dir(&dir).unwrap();
        for name in [LOG, TRACE, "resume.txt", "Aerth.gpkg-journal.bak"] {
            std::fs::write(dir.join(name), name).unwrap();
        }
        std::fs::write(root.path().join("settings.txt"), "secret").unwrap();
        std::fs::write(root.path().join("other.gpkg"), "secret").unwrap();
        std::fs::create_dir(dir.join("Folder.gpkg")).unwrap();
        drop(session(&dir));
        let documents = Documents::new(dir, root.path().join("staging")).unwrap();
        (root, documents)
    }

    fn session(dir: &Path) -> Session {
        Session::open(&dir.join("Aerth.gpkg"), &mut World::sample()).unwrap()
    }

    #[test]
    fn the_list_has_the_worlds_the_log_and_the_traces_only() {
        let (_root, documents) = app();
        assert_eq!(documents.list().unwrap(), ["Aerth.gpkg", LOG, TRACE]);
        let kind = |id| documents.find(id).unwrap().kind;
        assert_eq!(kind("Aerth.gpkg"), Kind::World { open: false });
        assert_eq!(kind(LOG), Kind::Log);
        assert_eq!(kind(TRACE), Kind::Trace);
        assert_eq!(documents.find(LOG).unwrap().size, LOG.len() as u64);
    }

    #[test]
    fn no_document_is_outside_the_projects_folder() {
        let (root, documents) = app();
        let outside = root.path().join("other.gpkg");
        let mut ids: Vec<String> = [
            "../other.gpkg",
            "../settings.txt",
            "../Projects/Aerth.gpkg",
            "./Aerth.gpkg",
            "Aerth.gpkg/",
            "Aerth.gpkg/../../other.gpkg",
            "Folder.gpkg",
            "resume.txt",
            "",
            ".",
            "..",
            ".gpkg",
            "..gpkg",
            "a\0.gpkg",
        ]
        .map(String::from)
        .to_vec();
        ids.push(outside.to_str().unwrap().to_string());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, documents.dir.join("Link.gpkg")).unwrap();
            ids.push("Link.gpkg".to_string());
        }
        for id in &ids {
            assert!(documents.find(id).is_err(), "find {id:?}");
            assert!(documents.read(id).is_err(), "read {id:?}");
            for keep in [true, false] {
                assert!(documents.start_write(id, keep).is_err(), "write {id:?}");
            }
            assert!(documents.rename(id, "New.gpkg").is_err(), "rename {id:?}");
            assert!(documents.delete(id).is_err(), "delete {id:?}");
        }
        for name in ["../New.gpkg", "/New.gpkg", "a/New.gpkg", "..", "", ".gpkg"] {
            assert!(documents.create(name).is_err(), "create {name:?}");
            let renamed = documents.rename("Aerth.gpkg", name);
            assert!(renamed.is_err(), "rename to {name:?}");
        }
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "secret");
        assert_eq!(documents.list().unwrap(), ["Aerth.gpkg", LOG, TRACE]);
    }

    #[test]
    fn a_copy_of_the_open_world_holds_the_last_save() {
        let (_root, documents) = app();
        let mut doc = World::sample();
        let path = documents.dir.join("Aerth.gpkg");
        let session = Session::open(&path, &mut doc).unwrap();
        let copy = documents.read("Aerth.gpkg").unwrap();
        let read = |path: &Path| vale_store::read_project(path).unwrap().1;
        assert_eq!(read(&copy), read(&path));
        drop(session);
    }

    #[test]
    fn the_open_world_does_not_change() {
        let (_root, documents) = app();
        let session = session(&documents.dir);
        let id = "Aerth.gpkg";
        assert_eq!(documents.find(id).unwrap().kind, Kind::World { open: true });
        assert!(documents.rename(id, "New").is_err());
        assert!(documents.delete(id).is_err());
        assert!(documents.start_write(id, false).is_err());
        assert!(documents.start_write(id, true).is_err());
        drop(session);
        assert_eq!(documents.rename(id, "New").unwrap(), "New.gpkg");
        documents.delete("New.gpkg").unwrap();
        assert_eq!(documents.list().unwrap(), [LOG, TRACE]);
    }

    #[test]
    fn a_world_that_opens_during_a_write_stays() {
        let (_root, documents) = app();
        let staging = documents.start_write("Aerth.gpkg", false).unwrap();
        std::fs::write(&staging, "new").unwrap();
        let session = session(&documents.dir);
        documents.end_write("Aerth.gpkg", &staging, true).unwrap();
        drop(session);
        let text = std::fs::read(documents.dir.join("Aerth 2.gpkg")).unwrap();
        assert_eq!(text, b"new");
        assert!(vale_store::summary(&documents.dir.join("Aerth.gpkg")).is_ok());
    }

    #[test]
    fn a_file_that_is_copied_in_is_in_the_list_after_its_write() {
        let (_root, documents) = app();
        let events = SystemEvents::default();
        documents.set_events(events.clone());
        let id = documents.create("Aerth.GPKG").unwrap();
        assert_eq!(id, "Aerth 2.gpkg");
        assert_eq!(documents.find(&id).unwrap().size, 0);
        assert!(!documents.list().unwrap().contains(&id));
        assert!(!events.take_projects_changed());

        let world = documents.read("Aerth.gpkg").unwrap();
        let staging = documents.start_write(&id, false).unwrap();
        std::fs::copy(&world, &staging).unwrap();
        documents.end_write(&id, &staging, true).unwrap();
        assert!(events.take_projects_changed());
        let paths: Vec<PathBuf> = (crate::projects::list(&documents.dir).into_iter())
            .filter(|entry| entry.error.is_none())
            .map(|entry| entry.path)
            .collect();
        assert!(paths.contains(&documents.dir.join(&id)), "{paths:?}");
        assert!(documents.create("notes.txt").is_err());
    }

    #[test]
    fn a_write_that_fails_changes_nothing() {
        let (_root, documents) = app();
        let id = documents.create("New.gpkg").unwrap();
        for id in [id.as_str(), "Aerth.gpkg"] {
            let staging = documents.start_write(id, false).unwrap();
            std::fs::write(&staging, "half").unwrap();
            documents.end_write(id, &staging, false).unwrap();
            assert!(!staging.exists());
        }
        assert!(documents.find(&id).is_err());
        assert!(vale_store::summary(&documents.dir.join("Aerth.gpkg")).is_ok());
    }

    #[test]
    fn a_write_removes_the_journal_of_the_old_file() {
        let (_root, documents) = app();
        let journal = journal(&documents.dir.join("Aerth.gpkg"));
        std::fs::write(&journal, "old").unwrap();
        let staging = documents.start_write("Aerth.gpkg", true).unwrap();
        documents.end_write("Aerth.gpkg", &staging, true).unwrap();
        assert!(!journal.exists());
        assert_eq!(documents.list().unwrap().len(), 3);
    }

    #[test]
    fn a_file_that_is_not_a_world_does_not_replace_a_world() {
        let (_root, documents) = app();
        let staging = documents.start_write("Aerth.gpkg", false).unwrap();
        std::fs::write(&staging, "half").unwrap();
        documents.end_write("Aerth.gpkg", &staging, true).unwrap();
        assert!(vale_store::summary(&documents.dir.join("Aerth.gpkg")).is_ok());
        assert!(documents.dir.join("Aerth 2.gpkg").exists());
    }

    #[test]
    fn the_log_and_the_traces_are_read_only() {
        let (_root, documents) = app();
        for id in [LOG, TRACE] {
            let copy = documents.read(id).unwrap();
            assert_eq!(std::fs::read_to_string(copy).unwrap(), id);
            assert!(documents.start_write(id, false).is_err());
            assert!(documents.rename(id, "New.gpkg").is_err());
            assert!(documents.delete(id).is_err());
        }
    }
}
