//! Files that the system gives to the app, and the file services of a
//! folder that a sync service owns.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use vale_shell::files::{Availability, Files, PlainFiles, Version};
pub use vale_shell::picker::{ExportEvent, ExportQueue, PickQueue};

#[cfg(target_os = "ios")]
pub mod cloud;
pub mod kind;
#[cfg(target_os = "ios")]
pub mod uikit;

pub use kind::FileKind;

/// The folder of the temporary files of the app. Android has no shared one,
/// so it is the cache folder of the app.
fn temp_dir() -> PathBuf {
    let private = crate::projects::ANDROID_DIR.get();
    match private.and_then(|dir| dir.parent()) {
        Some(app) => app.join("cache"),
        None => std::env::temp_dir(),
    }
}

/// The folder of the export files that wait for the Files app or for the
/// share sheet.
pub fn export_dir() -> PathBuf {
    temp_dir().join("vale-export")
}

/// The folder of the copies of the files that the user picked on Android.
pub fn import_dir() -> PathBuf {
    temp_dir().join("vale-import")
}

/// The system does not tell when another app is done with a shared file, so
/// the file stays for this time.
const SHARE_TIME: Duration = Duration::from_secs(3600);

/// Makes a new folder in `dir` for the files of one export or one import,
/// and removes the folders that are older than `SHARE_TIME`.
pub fn new_folder(dir: &Path, now: SystemTime) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    for entry in std::fs::read_dir(dir)?.flatten() {
        let modified = entry.metadata().and_then(|m| m.modified());
        let age = modified.ok().and_then(|time| now.duration_since(time).ok());
        if age.is_some_and(|age| age > SHARE_TIME) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let time = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let mut number = time.as_millis();
    loop {
        let folder = dir.join(number.to_string());
        match std::fs::create_dir(&folder) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => number += 1,
            result => return result.map(|()| folder),
        }
    }
}

/// Removes the export files of the last run.
pub fn clear_exports() {
    let _ = std::fs::remove_dir_all(export_dir());
}

/// Removes the files of a folder. The folder stays.
pub fn clear_dir(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let _ = std::fs::remove_file(entry.path());
    }
}

/// The state of a file that the system gives or takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileNote {
    /// The app copies this picked file.
    Copying(String),
    /// The app could not read the picked file.
    ImportFailed,
    /// This text tells the end of a save.
    Saved(String),
}

impl FileNote {
    pub fn text(&self) -> String {
        match self {
            FileNote::Copying(name) => format!("Copying {name}…"),
            FileNote::ImportFailed => "Could not import file".to_string(),
            FileNote::Saved(text) => text.clone(),
        }
    }

    /// The time that the note shows. `None`: until the next note.
    pub fn time(&self) -> Option<Duration> {
        match self {
            FileNote::Copying(_) => None,
            FileNote::ImportFailed | FileNote::Saved(_) => Some(Duration::from_secs(5)),
        }
    }
}

/// What the system tells the app between two frames.
#[derive(Clone, Default)]
pub struct SystemEvents(Arc<Mutex<Events>>);

#[derive(Default)]
struct Events {
    opened: Vec<PathBuf>,
    cloud: Option<Option<PathBuf>>,
    low_memory: bool,
    file_note: Option<Option<FileNote>>,
    projects_changed: bool,
    wake: Option<Box<dyn Fn() + Send>>,
}

impl SystemEvents {
    fn change(&self, f: impl FnOnce(&mut Events)) {
        if let Ok(mut events) = self.0.lock() {
            f(&mut events);
            if let Some(wake) = &events.wake {
                wake();
            }
        }
    }

    /// Sets the function that asks the app for a new frame.
    pub fn set_wake(&self, wake: Box<dyn Fn() + Send>) {
        self.change(|events| events.wake = Some(wake));
    }

    /// The system asks the app to open a project file.
    pub fn open(&self, path: PathBuf) {
        self.change(|events| {
            if !events.opened.contains(&path) {
                events.opened.push(path);
            }
        });
    }

    /// The system gives the iCloud folder. `None`: the device has no iCloud
    /// Drive for the app.
    pub fn set_cloud(&self, dir: Option<PathBuf>) {
        self.change(|events| events.cloud = Some(dir));
    }

    /// Another app changed the files of the projects folder.
    pub fn change_projects(&self) {
        self.change(|events| events.projects_changed = true);
    }

    pub fn take_projects_changed(&self) -> bool {
        let mut events = self.0.lock();
        events
            .as_mut()
            .is_ok_and(|events| std::mem::take(&mut events.projects_changed))
    }

    pub fn take_opened(&self) -> Vec<PathBuf> {
        let mut events = self.0.lock();
        events
            .as_mut()
            .map(|events| std::mem::take(&mut events.opened))
            .unwrap_or_default()
    }

    /// The system has little free memory.
    pub fn warn_memory(&self) {
        self.change(|events| events.low_memory = true);
    }

    /// Sets or removes the note about a file.
    pub fn set_file_note(&self, note: Option<FileNote>) {
        self.change(|events| events.file_note = Some(note));
    }

    pub fn take_file_note(&self) -> Option<Option<FileNote>> {
        self.0.lock().ok()?.file_note.take()
    }

    pub fn take_low_memory(&self) -> bool {
        let mut events = self.0.lock();
        (events.as_mut()).is_ok_and(|events| std::mem::take(&mut events.low_memory))
    }

    pub fn take_cloud(&self) -> Option<Option<PathBuf>> {
        self.0.lock().ok()?.cloud.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_folder_keeps_the_files_of_the_last_hour() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join("vale-export");
        let now = SystemTime::now();
        let first = new_folder(&dir, now).unwrap();
        std::fs::write(first.join("a.pdf"), "x").unwrap();
        let second = new_folder(&dir, now).unwrap();
        assert_ne!(first, second);
        assert!(first.join("a.pdf").is_file());

        let later = now + SHARE_TIME + Duration::from_secs(60);
        let third = new_folder(&dir, later).unwrap();
        assert!(third.is_dir());
        assert!(!first.exists() && !second.exists());
    }

    #[test]
    fn clear_dir_removes_the_files_of_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("vale-export");
        // A folder that is not there is not an error.
        clear_dir(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["a.tif", "b.tif"] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        clear_dir(&folder);
        assert!(folder.is_dir());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    }
}
