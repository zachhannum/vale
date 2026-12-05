//! The measure of the device.

use std::time::{Duration, Instant};

use isotherm_app::app::{IsothermApp, Layout};
use isotherm_app::memory;

#[test]
fn the_measure_ends_soon_and_gives_a_finite_year() {
    let start = Instant::now();
    let mut app = IsothermApp::sample(Layout::Pad).unwrap();
    app.measure_device();
    while !app.take_device_measure() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the measure hangs"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let speed = app.speed.expect("a speed");
    let year = speed.year_seconds(None);
    assert!(year.is_finite() && year > 0.0, "{year}");
    eprintln!("{year:.1} s a year");
    assert!(memory::qualities(None).contains(&memory::SIM_GRID));
    eprintln!("the measure took {:.2?}", start.elapsed());
}

#[test]
#[ignore = "gpu"]
fn the_gpu_measure_gives_a_finite_year() {
    let start = Instant::now();
    let gpu = isotherm_gpu::Gpu::new(false).expect("a GPU");
    let planet = IsothermApp::sample(Layout::Pad)
        .unwrap()
        .doc
        .world
        .planet
        .clone();
    let world = isotherm_world::World::flat("Measure", planet, 8);
    let ms = memory::measure_gpu_ms_per_step(&gpu, &world).expect("a measure");
    eprintln!("the GPU measure took {:.2?}", start.elapsed());
    let speed = memory::Speed {
        cpu_ms: f64::INFINITY,
        gpu_ms: Some(ms),
    };
    let year = speed.year_seconds(Some(1 << 40));
    assert!(year.is_finite() && year > 0.0, "{year}");
    eprintln!("{year:.1} s a year");
}
