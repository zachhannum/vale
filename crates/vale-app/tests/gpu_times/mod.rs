//! The times of the GPU passes from a trace, for the tests that print them.

use vale_app::headless;

/// The hardware setup with the timestamps of the GPU, for the trace.
pub fn timed_setup() -> eframe::egui_wgpu::WgpuSetup {
    use eframe::egui_wgpu::{WgpuSetup, wgpu};
    let mut setup = headless::hardware_setup();
    if let WgpuSetup::CreateNew(create) = &mut setup {
        let base = create.device_descriptor.clone();
        create.device_descriptor = std::sync::Arc::new(move |adapter| {
            let mut descriptor = base(adapter);
            descriptor.required_features |= wgpu::Features::TIMESTAMP_QUERY;
            descriptor
        });
    }
    setup
}

/// The times of the frames of a stroke, in milliseconds, for each kind.
pub type Times = std::collections::BTreeMap<&'static str, Vec<f64>>;

/// Adds the times in a trace file. A frame that draws the layer gives the GPU
/// time of the layer pass, of the passes of the band lines, and of all passes.
/// Each frame gives the CPU time that draws the UI and the CPU time that
/// prepares the passes.
pub fn add_trace_times(path: &std::path::Path, times: &mut Times) {
    let text = std::fs::read_to_string(path).unwrap();
    let events: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut frames = std::collections::BTreeMap::<String, [f64; 3]>::new();
    let mut begins = Times::new();
    for event in events.as_array().unwrap() {
        let span = match event["name"].as_str() {
            Some("app.draw") => Some("CPU draw"),
            Some("prepare callbacks") => Some("CPU prepare"),
            _ => None,
        };
        if let Some(span) = span {
            let ms = event["ts"].as_f64().unwrap() / 1000.0;
            let begins = begins.entry(span).or_default();
            if event["ph"] == "B" {
                begins.push(ms);
            } else if let Some(begin) = begins.pop() {
                times.entry(span).or_default().push(ms - begin);
            }
        }
        let arg = |key: &str| event["args"][key].to_string().replace(['"', '\\'], "");
        if arg("message") != "gpu.pass" {
            continue;
        }
        let ms: f64 = arg("gpu_ms").parse().unwrap();
        let frame = frames.entry(arg("frame")).or_default();
        let pass = arg("pass");
        if pass.contains(" layer ") {
            frame[0] += ms;
        } else if pass.starts_with("edge ") {
            frame[1] += ms;
        }
        frame[2] += ms;
    }
    for [layer, lines, all] in frames.into_values().filter(|f| f[0] > 0.0) {
        times.entry("GPU layer pass").or_default().push(layer);
        times.entry("GPU line passes").or_default().push(lines);
        times.entry("GPU all").or_default().push(all);
    }
}

/// The median and the 95th percentile of the times of each kind.
pub fn summary(times: Times) -> String {
    let kinds = times.into_iter().map(|(kind, mut t)| {
        t.sort_by(f64::total_cmp);
        let at = |p: f64| t[((t.len() - 1) as f64 * p) as usize];
        format!("{kind} {:.2}/{:.2}", at(0.5), at(0.95))
    });
    kinds.collect::<Vec<_>>().join(", ")
}
