//! The performance trace. While a trace runs, the spans of `tracing` go to
//! a Chrome trace file, which Perfetto and `scripts/trace-summary.py` read.
//! On iOS, the file is in the Documents folder, next to the log file.
//!
//! The spans of the Vale crates, of eframe, and of egui-wgpu go to the
//! file, and so does the GPU time of each render pass, if the GPU has
//! timestamp queries. The finer spans of egui and wgpu stay out, because they make the
//! file too large.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tracing::level_filters::LevelFilter;
use tracing_chrome::{ChromeLayer, ChromeLayerBuilder, FlushGuard};
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::{Layered, SubscriberExt};
use tracing_subscriber::{Layer, Registry, reload};

use crate::settings::GraphicsBackend;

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
        .with_target("vale_gpu_time", LevelFilter::INFO)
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
    tracing::info!(supported = vale_gpu_time::supported(), "gpu.timer");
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

/// Writes the name of each layer of the project to the trace, with the ID
/// that the names of the GPU passes use: `r` and the raster ID, `i` and the
/// image ID, or `l` and the layer ID.
pub fn name_layers(project: &vale_store::Project) {
    for layer in project.layers() {
        let id = match layer.kind {
            vale_store::LayerKind::Raster(raster) => format!("r{}", raster.0),
            vale_store::LayerKind::Image(image) => format!("i{}", image.0),
            vale_store::LayerKind::Vector(_) => format!("l{}", layer.id.0),
        };
        tracing::info!(id, name = layer.name.as_str(), "layer.name");
    }
}

/// The wgpu configuration of the window. The device gets timestamp queries
/// if the adapter has them, so that a trace can hold the GPU time of each
/// pass, and a pipeline cache if the adapter has one. On Windows, the window
/// uses the backend `chosen`, unless `WGPU_BACKEND` names the backends. The
/// automatic backend does not load the Vulkan driver, because some Intel
/// Vulkan drivers crash.
pub fn wgpu_options(chosen: GraphicsBackend) -> eframe::egui_wgpu::WgpuConfiguration {
    let mut options = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(create) = &mut options.wgpu_setup {
        create.instance_descriptor.backends = window_backends(
            cfg!(target_os = "windows"),
            chosen,
            create.instance_descriptor.backends,
        );
        use eframe::egui_wgpu::wgpu::Features;
        let base = create.device_descriptor.clone();
        create.device_descriptor = std::sync::Arc::new(move |adapter| {
            let mut descriptor = base(adapter);
            descriptor.required_features |=
                adapter.features() & (Features::TIMESTAMP_QUERY | Features::PIPELINE_CACHE);
            if adapter.get_info().backend == eframe::egui_wgpu::wgpu::Backend::Gl {
                let limits = &mut descriptor.required_limits;
                let side = limits.max_texture_dimension_2d;
                *limits = gl_limits(&adapter.limits());
                limits.max_texture_dimension_2d = side;
            }
            descriptor
        });
    }
    options
}

/// The limits of a device of OpenGL. egui asks for those of WebGL, which has
/// no storage buffers, and the brushes need them. These limits are the
/// default ones, or those of the adapter where it has less.
fn gl_limits(adapter: &eframe::egui_wgpu::wgpu::Limits) -> eframe::egui_wgpu::wgpu::Limits {
    eframe::egui_wgpu::wgpu::Limits::default().or_worse_values_from(adapter)
}

/// The backends of the window. `default` is the choice of eframe, which
/// follows `WGPU_BACKEND`.
pub fn window_backends(
    windows: bool,
    chosen: GraphicsBackend,
    default: eframe::egui_wgpu::wgpu::Backends,
) -> eframe::egui_wgpu::wgpu::Backends {
    use eframe::egui_wgpu::wgpu::Backends;
    if windows && Backends::from_env().is_none() {
        chosen.backends()
    } else {
        default
    }
}

/// Gives the device of the window to the pass timer, and lets the timer
/// time the passes of egui.
pub fn attach_gpu(render_state: &eframe::egui_wgpu::RenderState) {
    vale_gpu_time::install(&render_state.device, &render_state.queue);
    tracing::info!(supported = vale_gpu_time::supported(), "gpu.timer");
    render_state
        .renderer
        .write()
        .callback_resources
        .insert(eframe::egui_wgpu::PassTimers(Box::new(GpuTimes)));
}

/// The pass timer of egui.
struct GpuTimes;

impl eframe::egui_wgpu::PassTimer for GpuTimes {
    fn pass(
        &self,
        device: &eframe::egui_wgpu::wgpu::Device,
        name: &str,
    ) -> Option<(eframe::egui_wgpu::wgpu::QuerySet, u32)> {
        vale_gpu_time::pass(device, name).map(|time| time.parts())
    }

    fn split_frame(&self) -> bool {
        vale_gpu_time::split_frame()
    }

    fn end_frame(&self, encoder: &mut eframe::egui_wgpu::wgpu::CommandEncoder) {
        vale_gpu_time::end_frame(encoder);
    }
}

/// The folder of the trace files.
pub fn dir() -> PathBuf {
    crate::projects::default_dir().unwrap_or_else(std::env::temp_dir)
}

/// The newest finished trace file in `dir`. The trace that still records
/// is not finished.
pub fn latest(dir: &Path) -> Option<PathBuf> {
    let running = RUNNING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|run| run.path.clone());
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_str()?;
            let time: u64 = name
                .strip_prefix("vale-trace-")?
                .strip_suffix(".json")?
                .parse()
                .ok()?;
            (Some(&path) != running.as_ref()).then_some((time, path))
        })
        .max_by_key(|(time, _)| *time)
        .map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_trace_is_the_newest_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(latest(dir.path()), None);
        for name in [
            "vale-trace-900.json",
            "vale-trace-1000.json",
            "vale-trace-x.json",
            "vale-log.txt",
        ] {
            std::fs::write(dir.path().join(name), "[]").unwrap();
        }
        assert_eq!(
            latest(dir.path()),
            Some(dir.path().join("vale-trace-1000.json"))
        );
    }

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
