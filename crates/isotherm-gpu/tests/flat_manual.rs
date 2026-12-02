//! Why the core cools on the flat world: the budget and the fields of the
//! Flat world on the preview at 32 and on the GPU core at 64, for 2 years.
//!
//! `DISPLAY=:99 cargo test --release -p isotherm-gpu --test flat_manual -- --ignored --nocapture`.

use isotherm_fields::Output;
use isotherm_gpu::{Gpu, GpuModel};
use isotherm_sim::grid::Grid;
use isotherm_sim::{Model, STEPS_PER_YEAR, Stepper};
use isotherm_world::{Planet, World};

fn mean_of(grid: &Grid, v: &[f32], lo: f64, hi: f64) -> f64 {
    let (mut s, mut w) = (0.0, 0.0);
    for (i, x) in v.iter().enumerate() {
        let lat = grid.lat_lon(i).0.to_degrees();
        if lat >= lo && lat < hi {
            s += f64::from(*x) * grid.area(i);
            w += grid.area(i);
        }
    }
    s / w
}

fn report(label: &str, model: &mut dyn Stepper) {
    for _ in 0..2 {
        model.run(u64::from(STEPS_PER_YEAR));
    }
    for (k, y) in model.years().iter().enumerate() {
        println!(
            "{label} year {k}: mean {:.2} C | absorbed {:.1} | outgoing {:.1} | imbalance {:.1} W/m2",
            y.mean_c,
            y.absorbed_w,
            y.outgoing_w,
            y.absorbed_w - y.outgoing_w
        );
    }
    let year = model.years().len() - 1;
    let _ = year;
    for out in [
        Output::IceCover,
        Output::CloudCover,
        Output::Humidity,
        Output::Precipitation,
        Output::Snowfall,
        Output::SoilWater,
        Output::Vegetation,
        Output::Runoff,
        Output::Temperature,
    ] {
        let f = model.means().field(out);
        let grid = Grid::new(f.face_size);
        let bands: Vec<String> = [
            (-90.0, -60.0),
            (-60.0, -30.0),
            (-30.0, 0.0),
            (0.0, 30.0),
            (30.0, 60.0),
            (60.0, 91.0),
        ]
        .iter()
        .map(|&(a, b)| format!("{:.2}", mean_of(&grid, &f.year, a, b)))
        .collect();
        println!(
            "{label} {:?}: global {:.3} | bands S90-60..N60-90: {}",
            out,
            mean_of(&grid, &f.year, -90.0, 91.0),
            bands.join(" ")
        );
    }
}

#[test]
#[ignore = "manual: 2 years of the flat world on the preview at 32 and the GPU core at 64, with budget and fields"]
fn manual_flat_world() {
    let world = World::flat("Flat", Planet::earth(), 64);
    report("preview32", &mut Model::new(&world, 32));
    let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
    let mut m = GpuModel::with_core(&gpu, &world, 64, None).unwrap();
    report("core64", &mut m);
}
