//! The measure of the device.

use std::time::{Duration, Instant};

use isotherm_app::app::{IsothermApp, Layout};
use isotherm_app::memory;

#[test]
fn the_measure_ends_soon_and_gives_a_finite_year_for_each_grid() {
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
    for n in memory::QUALITIES {
        let year = speed.year_seconds(n, None);
        assert!(year.is_finite() && year > 0.0, "grid {n}: {year}");
        eprintln!("grid {n}: {year:.1} s a year");
    }
    // The preview at 32 costs less than the core at 64.
    assert!(speed.year_seconds(32, None) < speed.year_seconds(64, None));
    let offered = memory::qualities(None, Some(&speed));
    assert_eq!(offered.first(), Some(&32));
    eprintln!("the measure took {:.2?}", start.elapsed());
}

#[test]
#[ignore = "gpu"]
fn the_gpu_measure_gives_a_finite_year_for_each_grid() {
    let start = Instant::now();
    let gpu = isotherm_gpu::Gpu::new(false).expect("a GPU");
    let planet = IsothermApp::sample(Layout::Pad)
        .unwrap()
        .doc
        .world
        .planet
        .clone();
    let world = isotherm_world::World::flat("Measure", planet, 8);
    let gpu_speed = memory::GpuSpeed::measure(&gpu, &world).expect("a measure");
    eprintln!("the GPU measure took {:.2?}", start.elapsed());
    let speed = memory::Speed {
        gpu: Some(gpu_speed),
        ..memory::Speed::cpu(1.0, f64::INFINITY)
    };
    for n in memory::QUALITIES {
        let year = speed.year_seconds(n, Some(1 << 40));
        assert!(year.is_finite() && year > 0.0, "grid {n}: {year}");
        eprintln!("grid {n}: {year:.1} s a year");
    }
}
