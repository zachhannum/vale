//! The brush suite on the GPU of the machine.

use eframe::egui_wgpu::wgpu::Backends;
use vale_app::brush_suite::{self, Case, Check, LARGE, Options, Report, SMALL};
use vale_app::settings::GraphicsBackend;
use vale_terrain::Mode;

/// Runs the suite in a folder that goes away after `look`. The adapter has a
/// backend of `WGPU_BACKEND`, if the variable is set.
fn run(face_size: usize, cases: &[Case], look: impl FnOnce(&Report)) {
    let dir = tempfile::tempdir().unwrap();
    let options = Options {
        dir: dir.path().to_path_buf(),
        backend: GraphicsBackend::default(),
        face_size,
    };
    let report = brush_suite::run(&options, cases).unwrap();
    eprintln!("{report}");
    if let Some(wanted) = Backends::from_env() {
        let mut names = wanted.iter_names().map(|(name, _)| name);
        assert!(
            names.any(|name| name.eq_ignore_ascii_case(&report.backend)),
            "the backend is {}, and not {wanted:?}",
            report.backend
        );
    }
    look(&report);
}

/// The modes share one device, and the pass timers of the app time them.
#[test]
#[ignore = "gpu"]
fn each_mode_passes_on_a_small_heightmap() {
    run(SMALL, &brush_suite::all(), |report| {
        assert!(report.passed(), "a mode failed");
        let modes: Vec<Mode> = report.modes.iter().map(|m| m.mode).collect();
        assert_eq!(modes, brush_suite::MODES);
        assert_eq!(report.devices, 1);
        assert!(report.seconds > 0.0);
        if let Some(trace) = &report.trace {
            let text = std::fs::read_to_string(trace).unwrap();
            let events: serde_json::Value = serde_json::from_str(&text).unwrap();
            let has = |e: &serde_json::Value, key: &str, name: &str| {
                let text = e["args"][key].as_str();
                text.is_some_and(|text| text.trim_matches('"') == name)
            };
            let timed = |e| has(e, "message", "gpu.pass") && has(e, "pass", "trench");
            assert!(events.as_array().unwrap().iter().any(timed));
        }
    });
}

#[test]
#[ignore = "gpu"]
fn each_kind_of_gpu_pass_passes_on_a_large_heightmap() {
    run(LARGE, &brush_suite::one_of_each_pass(), |report| {
        assert!(report.passed(), "a mode failed");
    });
}

/// A brush with a ceiling below the ground fails with its name, the check, and the device,
/// and the run goes on.
#[test]
#[ignore = "gpu"]
fn a_brush_that_changes_nothing_fails() {
    let weak = Case {
        settings: |brush| (brush.ceiling_on, brush.ceiling_m) = (true, brush.elevation.min),
        ..brush_suite::case(Mode::Raise)
    };
    run(SMALL, &[weak, brush_suite::case(Mode::Smooth)], |report| {
        let failures: Vec<_> = report.failures().collect();
        let checks: Vec<Check> = failures.iter().map(|f| f.check).collect();
        assert_eq!(checks, [Check::Heightmap, Check::Picture]);
        for failure in failures {
            assert_eq!(failure.mode, Mode::Raise);
            assert_eq!(failure.adapter, report.adapter);
            assert_eq!(failure.backend, report.backend);
            let text = failure.to_string();
            for part in ["Raise", &report.adapter, &report.backend, "0 wrong texels"] {
                assert!(text.contains(part), "{text}");
            }
        }
        assert!(report.modes[1].failures.is_empty());
    });
}
