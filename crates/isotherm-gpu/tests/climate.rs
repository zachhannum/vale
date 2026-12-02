//! The climate of the free air core on the GPU against the CPU. A free core
//! is chaotic, so the runs agree in their means and not step by step.
//!
//! Run it with `DISPLAY=:99 cargo test -p isotherm-gpu --test climate -- --ignored --nocapture`.

use std::f64::consts::PI;

use isotherm_fields::Output;
use isotherm_gpu::{Gpu, GpuModel};

use isotherm_sim::{Grid, Model, Params, STEPS_PER_YEAR, Stepper};

const FACE: usize = 64;
const CORE: usize = 16;
/// The bands of latitude of the zonal means, 30 degrees each.
const BANDS: usize = 6;

/// The tolerances of year 2 on the GPU against year 2 on the CPU.
const MEAN_K: f64 = 0.6;
const ZONAL_K: f64 = 2.0;
const CYCLE_SHARE: f64 = 0.15;

struct Climate {
    mean_c: f64,
    zonal: [f64; BANDS],
    /// The standard deviation of the monthly global means.
    cycle: f64,
}

fn climate(model: &mut dyn Stepper) -> Climate {
    model.run(2 * u64::from(STEPS_PER_YEAR));
    assert_eq!(model.end(), None, "{:?}", model.failure());
    assert_eq!(model.years().len(), 2);
    let grid = Grid::new(model.face_size());
    let t = model.means().field(Output::Temperature);
    let mut bands = [[0.0; 2]; BANDS];
    let mut months = [0.0; 12];
    for (m, month) in months.iter_mut().enumerate() {
        let mut sum = 0.0;
        for i in 0..grid.len() {
            let a = grid.area(i);
            let v = a * f64::from(t.months[m][i]);
            sum += v;
            let band =
                (((grid.lat_lon(i).0 + PI / 2.0) / PI * BANDS as f64) as usize).min(BANDS - 1);
            bands[band][0] += v;
            bands[band][1] += a;
        }
        *month = sum / (4.0 * PI);
    }
    let mean = months.iter().sum::<f64>() / 12.0;
    let cycle = (months.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / 12.0).sqrt();
    Climate {
        mean_c: model.years()[1].mean_c,
        zonal: bands.map(|[s, w]| s / w),
        cycle,
    }
}

#[test]
#[ignore = "gpu"]
fn the_climate_of_year_two_at_64_matches_the_cpu() {
    let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
    let world = isotherm_import::earth().unwrap();
    let start = std::time::Instant::now();
    let cpu = climate(&mut Model::with_core(&world, FACE, Params::earth(), CORE));
    let cpu_time = start.elapsed();
    let start = std::time::Instant::now();
    let on_gpu = climate(&mut GpuModel::with_core(&gpu, &world, FACE, Some(CORE)).unwrap());
    eprintln!("time: cpu {cpu_time:.1?}, gpu {:.1?}", start.elapsed());
    eprintln!(
        "global mean: cpu {:.2} gpu {:.2}",
        cpu.mean_c, on_gpu.mean_c
    );
    eprintln!(
        "monthly spread: cpu {:.3} gpu {:.3}",
        cpu.cycle, on_gpu.cycle
    );
    for b in 0..BANDS {
        eprintln!(
            "band {} to {}: cpu {:.2} gpu {:.2}",
            b as i32 * 30 - 90,
            b as i32 * 30 - 60,
            cpu.zonal[b],
            on_gpu.zonal[b]
        );
    }
    assert!((cpu.mean_c - on_gpu.mean_c).abs() < MEAN_K);
    for b in 0..BANDS {
        assert!((cpu.zonal[b] - on_gpu.zonal[b]).abs() < ZONAL_K, "band {b}");
    }
    assert!((on_gpu.cycle / cpu.cycle - 1.0).abs() < CYCLE_SHARE);
}
