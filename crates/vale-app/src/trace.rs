//! The performance trace. While a trace runs, the spans of `tracing` go to
//! a Chrome trace file, which Perfetto and `scripts/trace-summary.py` read.
//! On iOS, the file is in the Documents folder, next to the log file.
//!
//! The spans of the Vale crates, of eframe, and of egui-wgpu go to the
//! file. The finer spans of egui and wgpu stay out, because they make the
//! file too large.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tracing::level_filters::LevelFilter;
use tracing_chrome::{ChromeLayer, ChromeLayerBuilder, FlushGuard};
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::{Layered, SubscriberExt};
use tracing_subscriber::{Layer, Registry, reload};

type Chrome = Layered<ChromeLayer<Registry>, Targets, Registry>;

struct Running {
    path: PathBuf,
    start: Instant,
    _guard: FlushGuard,
}

static HANDLE: OnceLock<reload::Handle<Option<Chrome>, Registry>> = OnceLock::new();
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

/// The targets that go to the file.
fn targets() -> Targets {
    Targets::new()
        .with_target("vale_app", LevelFilter::INFO)
        .with_target("vale_globe", LevelFilter::INFO)
        .with_target("vale_store", LevelFilter::INFO)
        .with_target("vale_shell", LevelFilter::INFO)
        .with_target("vale_terrain", LevelFilter::INFO)
        .with_target("eframe", LevelFilter::INFO)
        .with_target("egui_wgpu", LevelFilter::INFO)
}

/// Makes the trace the subscriber of the process. With no trace running,
/// each span is off, and costs one check of its call site. Call it one
/// time, at the start.
pub fn install() {
    let (layer, handle) = reload::Layer::new(None::<Chrome>);
    if tracing::subscriber::set_global_default(Registry::default().with(layer)).is_ok() {
        let _ = HANDLE.set(handle);
    }
}

/// The name of a new trace file.
fn file_name() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!("vale-trace-{seconds}.json")
}

/// Starts a trace in the folder `dir`. Returns the path of the file.
pub fn start(dir: &Path) -> Result<PathBuf, String> {
    let handle = HANDLE.get().ok_or("The trace is not installed.")?;
    let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(run) = running.as_ref() {
        return Ok(run.path.clone());
    }
    let path = dir.join(file_name());
    std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let (layer, guard) = ChromeLayerBuilder::new()
        .file(&path)
        .include_args(true)
        .build();
    handle
        .reload(Some(targets().and_then(layer)))
        .map_err(|e| e.to_string())?;
    crate::log_file::write(&format!("trace start {}", path.display()));
    if let Some(state) = crate::log_file::thermal_state() {
        tracing::info!(state, "thermal");
    }
    *running = Some(Running {
        path: path.clone(),
        start: Instant::now(),
        _guard: guard,
    });
    Ok(path)
}

/// Stops the trace and finishes its file. Returns the path of the file.
pub fn stop() -> Option<PathBuf> {
    let run = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).take()?;
    if let Some(handle) = HANDLE.get() {
        let _ = handle.reload(None);
    }
    let path = run.path.clone();
    // The guard writes the end of the file when it drops.
    drop(run);
    crate::log_file::write(&format!("trace stop {}", path.display()));
    Some(path)
}

/// The seconds since the start of the running trace.
pub fn running_seconds() -> Option<f64> {
    let running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    running.as_ref().map(|r| r.start.elapsed().as_secs_f64())
}

/// The folder of the trace files.
pub fn dir() -> PathBuf {
    crate::projects::default_dir().unwrap_or_else(std::env::temp_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trace_writes_the_spans_of_vale() {
        install();
        let dir = tempfile::tempdir().unwrap();
        let path = start(dir.path()).unwrap();
        {
            let _span = tracing::info_span!("test_span", tiles = 3).entered();
        }
        assert_eq!(stop(), Some(path.clone()));
        let text = std::fs::read_to_string(&path).unwrap();
        let events: serde_json::Value = serde_json::from_str(&text).unwrap();
        let names: Vec<&str> = events
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["name"].as_str())
            .collect();
        assert!(names.contains(&"test_span"), "{names:?}");
        assert_eq!(stop(), None);
    }
}
