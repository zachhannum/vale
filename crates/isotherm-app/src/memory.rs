//! The grid sizes that fit in the memory that the system gives the app, and
//! that the device runs fast enough.

use std::time::Instant;

use isotherm_fields::cells;
use isotherm_gpu::{Gpu, GpuModel};
use isotherm_sim::memory::{ledger_bytes, model_bytes, setup_bytes, snapshot_bytes};
use isotherm_sim::ops::Stencil;
use isotherm_sim::{Fine, Grid, Model, STEPS_PER_MONTH, STEPS_PER_YEAR, Stepper};
use isotherm_world::World;
pub use vale_shell::memory::{available, set_test_available};

/// The face sizes of the quality setting.
pub const QUALITIES: [usize; 4] = [32, 64, 128, 256];

/// The memory that stays free for the terrain, the globe, and the rest of
/// the app.
pub const RESERVE: u64 = 256 << 20;

/// The budget where the system gives no limit.
pub const FIXED_BUDGET: u64 = 1 << 30;

/// The longest time of a model year that the quality setting offers, in
/// seconds.
pub const YEAR_LIMIT_S: f64 = 60.0;

/// The time of a step at each face size of [`QUALITIES`], relative to 32,
/// as a desktop CPU measures it.
pub const STEP_FACTORS: [f64; 4] = [1.0, 4.7, 25.3, 140.4];

/// The time of a model year at face size `n`, in seconds, from the time of
/// a step at 32 in milliseconds.
pub fn year_seconds(ms_per_step_32: f64, face_size: usize) -> f64 {
    let factor = QUALITIES
        .iter()
        .position(|&n| n == face_size)
        .map_or(f64::INFINITY, |i| STEP_FACTORS[i]);
    ms_per_step_32 * factor * f64::from(STEPS_PER_YEAR) / 1000.0
}

/// The time of a step at 32 on this device, in milliseconds: the mean of a
/// few steps of `world`, after two steps that warm the caches.
pub fn measure_ms_per_step(world: &World) -> f64 {
    let mut model = Model::new(world, 32);
    model.run(2);
    let steps = 8;
    let start = Instant::now();
    model.run(steps);
    start.elapsed().as_secs_f64() * 1000.0 / steps as f64
}

/// The time of a step of the GPU model at face size `n` on `gpu`, in
/// milliseconds: the time of one month after a month that compiles the
/// shaders. A month ends with a readback, so the time holds all of its
/// work. `None` if the model does not start or its run ends.
pub fn measure_gpu_ms_per_step(gpu: &Gpu, world: &World, face_size: usize) -> Option<f64> {
    let mut model = GpuModel::new(gpu, world, face_size).ok()?;
    let month = u64::from(STEPS_PER_MONTH);
    if Stepper::run(&mut model, month) < month {
        return None;
    }
    let start = Instant::now();
    let took = Stepper::run(&mut model, month);
    (took == month).then(|| start.elapsed().as_secs_f64() * 1000.0 / month as f64)
}

/// The measured time of a GPU step at 32 and 128, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuSpeed {
    pub ms_32: f64,
    pub ms_128: f64,
}

impl GpuSpeed {
    /// Measures the GPU step at 32 and 128.
    pub fn measure(gpu: &Gpu, world: &World) -> Option<GpuSpeed> {
        Some(GpuSpeed {
            ms_32: measure_gpu_ms_per_step(gpu, world, 32)?,
            ms_128: measure_gpu_ms_per_step(gpu, world, 128)?,
        })
    }

    /// The time of a step at face size `n`: a fixed time for the
    /// dispatches and a time for each cell, through the two measured
    /// points.
    pub fn ms(&self, face_size: usize) -> f64 {
        let (c32, c128) = (cells(32) as f64, cells(128) as f64);
        let per_cell = ((self.ms_128 - self.ms_32) / (c128 - c32)).max(0.0);
        let fixed = self.ms_32 - per_cell * c32;
        fixed + per_cell * cells(face_size) as f64
    }
}

/// The hardware that runs the steps of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Cpu,
    Gpu,
}

/// The measured speed of the CPU step and, once measured, the GPU step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    /// The time of a CPU step at 32, in milliseconds.
    pub cpu_ms_32: f64,
    pub gpu: Option<GpuSpeed>,
}

impl Speed {
    /// The speed of a device with the CPU step only.
    pub fn cpu(ms_32: f64) -> Speed {
        Speed {
            cpu_ms_32: ms_32,
            gpu: None,
        }
    }

    /// The time of a step of `engine` at face size `n`, in milliseconds.
    /// Infinite for a GPU with no measure, or a size outside [`QUALITIES`]
    /// on the CPU.
    pub fn ms_per_step(&self, engine: Engine, face_size: usize) -> f64 {
        match (engine, self.gpu) {
            (Engine::Cpu, _) => {
                year_seconds(self.cpu_ms_32, face_size) * 1000.0 / f64::from(STEPS_PER_YEAR)
            }
            (Engine::Gpu, Some(gpu)) => gpu.ms(face_size),
            (Engine::Gpu, None) => f64::INFINITY,
        }
    }

    /// The engine of a run at face size `n`: the faster engine whose run
    /// fits in `available`. The GPU only once it has a measure.
    pub fn engine_for(&self, face_size: usize, available: Option<u64>) -> Engine {
        let gpu = self.ms_per_step(Engine::Gpu, face_size);
        if self.gpu.is_some()
            && fits(Engine::Gpu, face_size, available)
            && (gpu < self.ms_per_step(Engine::Cpu, face_size)
                || !fits(Engine::Cpu, face_size, available))
        {
            Engine::Gpu
        } else {
            Engine::Cpu
        }
    }

    /// The time of a model year at face size `n` on the engine of
    /// [`Speed::engine_for`], in seconds.
    pub fn year_seconds(&self, face_size: usize, available: Option<u64>) -> f64 {
        let engine = self.engine_for(face_size, available);
        self.ms_per_step(engine, face_size) * f64::from(STEPS_PER_YEAR) / 1000.0
    }
}

/// The layer of the globe at the resolution of a terrain of face size
/// `face_size`, at its peak: the copy of the terrain in the tables of the
/// fine values, and the levels of the layer on the worker, on the globe, on
/// their way to the GPU, and on the GPU.
pub fn layer_bytes(face_size: usize) -> u64 {
    Fine::terrain_bytes(face_size) + cells(face_size) as u64 * 2 * 4
}

/// The memory that the system gives a run, from the memory that it gives
/// the app: `available` or the fixed budget, less the layer of the globe
/// of a terrain of face size `terrain_face_size`.
pub fn budget(available: Option<u64>, terrain_face_size: usize) -> Option<u64> {
    let total = available.unwrap_or(FIXED_BUDGET);
    Some(total.saturating_sub(layer_bytes(terrain_face_size)))
}

/// The memory that a run of face size `n` needs at its peak: the model, one
/// copy of the state during a save, and the tables of the fine values of
/// its grid.
pub fn run_bytes(face_size: usize) -> u64 {
    model_bytes(face_size) + snapshot_bytes(face_size) + Fine::grid_bytes(face_size)
}

/// The memory that a run of face size `n` on the GPU needs at its peak: the
/// buffers on the GPU, the ledger, what the model keeps on the CPU, and the
/// tables of the
/// fine values of its grid, and the larger of one copy of the state during
/// a save and the tables that the model builds at its start.
pub fn gpu_run_bytes(face_size: usize) -> u64 {
    let n = cells(face_size) as u64;
    let kept = GpuModel::bytes(face_size)
        + ledger_bytes(face_size)
        + GpuModel::host_bytes(face_size)
        + Fine::grid_bytes(face_size);
    // The grid and its coarse grids, the stencil of one grid, the state and
    // the water in f64, the terrain, and the tables on their way to the GPU.
    let start = n * (Grid::bytes_per_cell() * 4 / 3 + Stencil::BYTES_PER_CELL + 12 * 8 + 288)
        + Stencil::mixed_bytes(face_size)
        + setup_bytes(face_size);
    kept + snapshot_bytes(face_size).max(start)
}

/// True if a run of `engine` at face size `n` fits in `available` with
/// `RESERVE` left. `None`: the fixed budget.
pub fn fits(engine: Engine, face_size: usize, available: Option<u64>) -> bool {
    let bytes = match engine {
        Engine::Cpu => run_bytes(face_size),
        Engine::Gpu => gpu_run_bytes(face_size),
    };
    bytes + RESERVE <= available.unwrap_or(FIXED_BUDGET)
}

/// The face sizes whose run fits in `available` with `RESERVE` left.
/// `None`: the fixed budget. The smallest size is always offered.
pub fn offered(available: Option<u64>) -> Vec<usize> {
    QUALITIES
        .into_iter()
        .enumerate()
        .filter(|&(i, n)| i == 0 || fits(Engine::Cpu, n, available))
        .map(|(_, n)| n)
        .collect()
}

/// The face sizes of the quality setting: the sizes whose run on the
/// engine of [`Speed::engine_for`] fits and takes at most [`YEAR_LIMIT_S`]
/// for a model year. `speed`: the measured speed, or `None` before the
/// measurement, which offers 32 only.
pub fn qualities(available: Option<u64>, speed: Option<&Speed>) -> Vec<usize> {
    QUALITIES
        .into_iter()
        .enumerate()
        .filter(|&(i, n)| {
            i == 0
                || speed.is_some_and(|s| {
                    fits(s.engine_for(n, available), n, available)
                        && s.year_seconds(n, available) <= YEAR_LIMIT_S
                })
        })
        .map(|(_, n)| n)
        .collect()
}

/// The face size of a new run: the grid of the live view.
pub fn default_quality(offered: &[usize]) -> usize {
    offered.first().copied().unwrap_or(QUALITIES[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_holds_the_model_and_a_snapshot() {
        for n in QUALITIES {
            assert!(run_bytes(n) >= model_bytes(n) + snapshot_bytes(n));
        }
    }

    #[test]
    fn the_offered_sizes_grow_with_the_memory() {
        assert_eq!(offered(Some(0)), vec![32]);
        assert_eq!(offered(Some(RESERVE + run_bytes(64))), vec![32, 64]);
        assert_eq!(offered(None), vec![32, 64, 128]);
        let mut last = 0;
        for mb in (0..2048).step_by(64) {
            let sizes = offered(Some(mb << 20));
            assert_eq!(sizes[..], QUALITIES[..sizes.len()]);
            assert!(sizes.len() >= last);
            last = sizes.len();
        }
    }

    #[test]
    fn the_memory_of_a_run_is_the_table_of_the_design() {
        // The table "Memory of a run" in `docs/isotherm/DESIGN.md`, in MB of
        // 2^20 bytes.
        let table = [(32, 43.3), (64, 172.8), (128, 642.4), (256, 2520.2)];
        for (n, mb) in table {
            let got = run_bytes(n) as f64 / f64::from(1 << 20);
            assert!((got - mb).abs() < 0.05, "{n}: {got:.2} MB");
        }
    }

    #[test]
    fn the_layer_of_the_globe_is_the_size_of_the_design() {
        // `docs/isotherm/DESIGN.md`: 10 bytes for each texel of the terrain.
        let mb = |f| layer_bytes(f) as f64 / f64::from(1 << 20);
        assert!((mb(256) - 3.8).abs() < 0.05, "{}", mb(256));
        assert!((mb(2048) - 240.0).abs() < 0.05, "{}", mb(2048));
        let budget = budget(Some(1 << 30), 2048).unwrap();
        assert_eq!(budget, (1 << 30) - layer_bytes(2048));
    }

    #[test]
    fn the_memory_of_a_gpu_run_is_the_table_of_the_design() {
        let table = [(32, 42.0), (64, 167.7), (128, 621.8), (256, 2438.0)];
        for (n, mb) in table {
            let got = gpu_run_bytes(n) as f64 / f64::from(1 << 20);
            assert!((got - mb).abs() < 0.05, "{n}: {got:.2} MB");
        }
    }

    #[test]
    fn the_quality_setting_offers_the_grids_that_run_a_year_in_a_minute() {
        // 4 ms per step: a year takes 1.4 s at 32, 6.8 s at 64, 36 s at 128,
        // and 202 s at 256.
        let all = Some(u64::MAX);
        let cpu = |ms| Some(Speed::cpu(ms));
        assert_eq!(qualities(all, cpu(4.0).as_ref()), vec![32, 64, 128]);
        assert_eq!(qualities(all, cpu(1.0).as_ref()), QUALITIES.to_vec());
        assert_eq!(qualities(all, cpu(1000.0).as_ref()), vec![32]);
        assert_eq!(qualities(all, None), vec![32]);
        // The memory still limits the grids of a fast device.
        assert_eq!(qualities(Some(0), cpu(0.1).as_ref()), vec![32]);
        assert!((year_seconds(4.0, 32) - 1.44).abs() < 1e-9);
        assert!((year_seconds(4.0, 128) - 36.432).abs() < 1e-9);
        assert_eq!(default_quality(&qualities(None, None)), 32);
    }

    /// A GPU of llvmpipe: 12 ms at 32 and 51 ms at 128, so 175.8 ms at 256.
    const LLVMPIPE: GpuSpeed = GpuSpeed {
        ms_32: 12.0,
        ms_128: 51.0,
    };

    #[test]
    fn the_gpu_time_is_a_fixed_time_and_a_time_for_each_cell() {
        assert!((LLVMPIPE.ms(32) - 12.0).abs() < 1e-9);
        assert!((LLVMPIPE.ms(128) - 51.0).abs() < 1e-9);
        assert!(
            (LLVMPIPE.ms(256) - 175.8).abs() < 1e-9,
            "{}",
            LLVMPIPE.ms(256)
        );
        assert!(LLVMPIPE.ms(64) > 12.0 && LLVMPIPE.ms(64) < 51.0);
        // A faster large grid does not give a negative time for each cell.
        let flat = GpuSpeed {
            ms_32: 10.0,
            ms_128: 9.0,
        };
        assert_eq!(flat.ms(256), 10.0);
    }

    #[test]
    fn the_app_uses_the_gpu_only_where_it_is_faster() {
        let all = Some(u64::MAX);
        // A CPU of 4 ms at 32: 4, 18.8, 101, and 562 ms a step.
        let speed = Speed {
            cpu_ms_32: 4.0,
            gpu: Some(LLVMPIPE),
        };
        assert_eq!(speed.engine_for(32, all), Engine::Cpu);
        assert_eq!(speed.engine_for(64, all), Engine::Cpu);
        assert_eq!(speed.engine_for(128, all), Engine::Gpu);
        assert_eq!(speed.engine_for(256, all), Engine::Gpu);
        for n in QUALITIES {
            let engine = speed.engine_for(n, all);
            let other = match engine {
                Engine::Cpu => Engine::Gpu,
                Engine::Gpu => Engine::Cpu,
            };
            assert!(speed.ms_per_step(engine, n) <= speed.ms_per_step(other, n));
        }
        // A slow GPU is never used, and no GPU is never used.
        let slow = Speed {
            cpu_ms_32: 4.0,
            gpu: Some(GpuSpeed {
                ms_32: 100.0,
                ms_128: 4000.0,
            }),
        };
        let none = Speed::cpu(4.0);
        for n in QUALITIES {
            assert_eq!(slow.engine_for(n, all), Engine::Cpu);
            assert_eq!(none.engine_for(n, all), Engine::Cpu);
        }
        // A faster GPU whose run does not fit is not used.
        let fast = Speed {
            cpu_ms_32: 4.0,
            gpu: Some(GpuSpeed {
                ms_32: 1.0,
                ms_128: 2.0,
            }),
        };
        assert_eq!(fast.engine_for(256, all), Engine::Gpu);
        assert_eq!(fast.engine_for(256, Some(0)), Engine::Cpu);
        // A slower GPU whose run fits where the CPU run does not is used.
        let budget = Some(RESERVE + gpu_run_bytes(256));
        assert!(!fits(Engine::Cpu, 256, budget));
        assert_eq!(slow.engine_for(256, budget), Engine::Gpu);
        assert_eq!(none.engine_for(256, budget), Engine::Cpu);
    }

    #[test]
    fn a_fast_gpu_offers_256_where_the_cpu_alone_does_not() {
        let all = Some(u64::MAX);
        let cpu = Speed::cpu(4.0);
        assert_eq!(qualities(all, Some(&cpu)), vec![32, 64, 128]);
        // 175.8 ms a step: a year takes 63 s. 157 ms a step: 57 s.
        let llvmpipe = Speed {
            gpu: Some(LLVMPIPE),
            ..cpu
        };
        assert_eq!(qualities(all, Some(&llvmpipe)), vec![32, 64, 128]);
        let fast = Speed {
            gpu: Some(GpuSpeed {
                ms_32: 10.0,
                ms_128: 45.0,
            }),
            ..cpu
        };
        assert!(fast.year_seconds(256, all) <= YEAR_LIMIT_S);
        assert_eq!(qualities(all, Some(&fast)), QUALITIES.to_vec());
        // The GPU does not take away a grid that the CPU runs.
        let slow = Speed {
            gpu: Some(GpuSpeed {
                ms_32: 100.0,
                ms_128: 4000.0,
            }),
            ..cpu
        };
        assert_eq!(qualities(all, Some(&slow)), vec![32, 64, 128]);
        // A GPU run of 256 fits where a CPU run does not.
        let budget = Some(RESERVE + gpu_run_bytes(256));
        assert_eq!(qualities(budget, Some(&fast)), QUALITIES.to_vec());
        assert!(!offered(budget).contains(&256));
    }

    #[test]
    fn a_gpu_run_of_256_needs_less_memory_than_a_cpu_run() {
        assert!(gpu_run_bytes(256) < run_bytes(256));
    }

    #[test]
    fn the_memory_of_a_gpu_run_holds_the_buffers_on_the_gpu() {
        for n in QUALITIES {
            let floor = GpuModel::bytes(n) + ledger_bytes(n) + snapshot_bytes(n);
            assert!(gpu_run_bytes(n) >= floor, "{n}");
            assert!(GpuModel::bytes(n) > 0);
        }
    }

    #[test]
    fn a_step_takes_a_measured_time() {
        let world = World::flat("Flat", isotherm_world::Planet::earth(), 8);
        let ms = measure_ms_per_step(&world);
        assert!(ms > 0.0 && ms.is_finite(), "{ms}");
    }
}
