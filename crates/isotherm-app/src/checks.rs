//! The folder of the files of a run of the checks against observations:
//! the values of each cell, the checks, the report, the yearly log, and
//! the run as a world file.

use std::path::{Path, PathBuf};

use isotherm_sim::{RunState, YearSummary};
use isotherm_store::{RunFile, WorldFile};

use crate::document::Document;

/// The folder of the files of the checks of the world of `doc` at face size
/// `face_size`: a folder named after the world and the grid in
/// `ISOTHERM_CHECKS_DIR`, else in `target/isotherm/checks`.
pub fn dir(doc: &Document, face_size: usize) -> PathBuf {
    std::env::var_os("ISOTHERM_CHECKS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/isotherm/checks"))
        .join(crate::warm::name(doc, face_size))
}

/// The yearly log of a run as tab-separated values.
pub fn years_tsv(years: &[YearSummary]) -> String {
    let mut text = "year\tmean_c\tabsorbed_w_m2\toutgoing_w_m2\n".to_owned();
    for (k, y) in years.iter().enumerate() {
        text += &format!(
            "{}\t{:.3}\t{:.3}\t{:.3}\n",
            k + 1,
            y.mean_c,
            y.absorbed_w,
            y.outgoing_w
        );
    }
    text
}

/// Writes the world of `doc` and the run `state` to the world file
/// `world.gpkg` in `dir`. The run has the settings key of the new file, so
/// the app opens it as current.
pub fn write_world(dir: &Path, doc: &Document, mut state: RunState) -> Result<PathBuf, String> {
    let path = dir.join("world.gpkg");
    let error = |e: String| format!("Could not write {}: {e}", path.display());
    let _ = std::fs::remove_file(&path);
    WorldFile::create(&path, &doc.world, &doc.terrain_source())
        .map_err(|e| error(e.to_string()))?;
    let saved = Document::open(&path).map_err(error)?;
    state.settings_key = saved.settings_key(state.face_size);
    RunFile::open(&path)
        .and_then(|mut file| file.save_run(&state))
        .map_err(|e| error(e.to_string()))?;
    Ok(path)
}

/// Writes `text` to the file `name` in `dir`.
pub fn write(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    let path = dir.join(name);
    std::fs::write(&path, text).map_err(|e| format!("Could not write {}: {e}", path.display()))
}
