//! The warm state of `--warm-start`: the last state of a headless run of a
//! world at a grid, in a file of its own. A run of the same world at the
//! same grid can start from it after a change of the model.

use std::path::{Path, PathBuf};

use isotherm_sim::{RunState, STEPS_PER_YEAR};

use crate::document::Document;

/// The folder of the warm files: `ISOTHERM_WARM_DIR`, else
/// `target/isotherm/warm`.
pub fn dir() -> PathBuf {
    std::env::var_os("ISOTHERM_WARM_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/isotherm/warm"))
}

/// The warm file of the world of `doc` at face size `face_size` in `dir`.
/// The Earth preset has the name `earth`. A world file has its stem and a
/// short hash of its settings and its terrain revision.
pub fn path(dir: &Path, doc: &Document, face_size: usize) -> PathBuf {
    dir.join(format!("{}.run", name(doc, face_size)))
}

/// The name of the world of `doc` at face size `face_size` in the names of
/// its files.
pub fn name(doc: &Document, face_size: usize) -> String {
    match &doc.path {
        None => preset_name(face_size),
        Some(file) => {
            let stem = file.file_stem().unwrap_or_default().to_string_lossy();
            let hash = doc.settings_key(face_size) as u32;
            format!("{stem}-{hash:08x}-{face_size}")
        }
    }
}

/// The name of the files of a run of the preset, which has no world file.
pub fn preset_name(face_size: usize) -> String {
    format!("earth-{face_size}")
}

/// The state of the warm file at `path` as the start of a new run at face
/// size `face_size` with the settings key `key`, or why the run starts
/// cold. The start keeps the state of the model and its means, and it
/// clears the count of years, the log of the years, and the end, so the
/// stop rule needs new years of the current model.
pub fn load(path: &Path, face_size: usize, key: u64) -> Result<RunState, String> {
    let state = isotherm_store::load_warm_state(path)
        .map_err(|e| format!("could not read {}: {e}", path.display()))?
        .ok_or_else(|| format!("no warm state at {}", path.display()))?;
    if state.face_size != face_size {
        return Err(format!("{} is of another grid", path.display()));
    }
    if !state.step.is_multiple_of(u64::from(STEPS_PER_YEAR)) {
        return Err(format!("{} does not end a year", path.display()));
    }
    Ok(RunState {
        step: 0,
        settings_key: key,
        end: None,
        years: Vec::new(),
        year_energy: [0.0; 2],
        clear: Default::default(),
        ..state
    })
}

/// Writes `state` to the warm file at `path`, and makes its folder.
pub fn save(path: &Path, state: &RunState) -> Result<(), String> {
    let write = || -> Result<(), isotherm_store::StoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        isotherm_store::save_warm_state(path, state)
    };
    write().map_err(|e| format!("Could not save the warm state: {e}."))
}
