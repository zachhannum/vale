//! The grid sizes that fit in the memory that the system gives the app, and
//! that the device runs fast enough.

use std::time::Instant;

use isotherm_fields::cells;
use isotherm_gpu::{Gpu, GpuModel};
use isotherm_sim::memory::{ledger_bytes, model_bytes, setup_bytes, snapshot_bytes};
use isotherm_sim::ops::Stencil;
use isotherm_sim::{Fine, Grid, Model, STEPS_PER_YEAR, Stepper};
use isotherm_world::World;
pub use vale_shell::memory::set_test_available;

/// The face sizes of the quality setting.
pub const QUALITIES: [usize; 4] = [32, 64, 128, 256];

/// The face size of the grid that every run simulates.
pub const SIM_GRID: usize = 32;

/// The memory that stays free for the terrain, the globe, and the rest of
/// the app.
pub const RESERVE: u64 = 256 << 20;

/// The budget where the system gives no limit.
pub const FIXED_BUDGET: u64 = 1 << 30;

/// The share of the free memory of a desktop system that the app uses, in
/// percent.
pub const DESKTOP_SHARE_PERCENT: u64 = 75;

/// The memory that the system still gives the app, in bytes. On iOS, the
/// memory that the system gives before it stops the app. On a desktop
/// system, [`desktop_share`] of the memory that the system has free.
/// `None`: the app uses [`FIXED_BUDGET`].
pub fn available() -> Option<u64> {
    vale_shell::memory::available().or_else(|| desktop_free().map(desktop_share))
}

/// The share of `free` bytes of memory that the app uses on a desktop
/// system.
pub fn desktop_share(free: u64) -> u64 {
    (u128::from(free) * u128::from(DESKTOP_SHARE_PERCENT) / 100) as u64
}

/// The value of `MemAvailable` in the text of `/proc/meminfo`, in bytes.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_mem_available(meminfo: &str) -> Option<u64> {
    let line = meminfo.lines().find(|l| l.starts_with("MemAvailable:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    kb.checked_mul(1024).filter(|&b| b > 0)
}

#[cfg(target_os = "linux")]
fn desktop_free() -> Option<u64> {
    parse_mem_available(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(target_os = "macos")]
fn desktop_free() -> Option<u64> {
    // SAFETY: `stats` is a zeroed `vm_statistics64`, and `count` is its
    // size in words, as `host_statistics64` needs.
    let (stats, ok) = unsafe {
        let mut stats: libc::vm_statistics64 = std::mem::zeroed();
        let mut count = libc::HOST_VM_INFO64_COUNT;
        let status = libc::host_statistics64(
            libc::mach_host_self(),
            libc::HOST_VM_INFO64,
            (&raw mut stats).cast(),
            &mut count,
        );
        (stats, status == libc::KERN_SUCCESS)
    };
    // SAFETY: `sysconf` has no preconditions.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if !ok || page <= 0 {
        return None;
    }
    let pages = u64::from(stats.free_count)
        + u64::from(stats.inactive_count)
        + u64::from(stats.purgeable_count);
    Some(pages * page as u64).filter(|&b| b > 0)
}

#[cfg(target_os = "windows")]
fn desktop_free() -> Option<u64> {
    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        memory_load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    }
    let mut status = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    // SAFETY: `status` is a valid buffer with its `length` set.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    (ok != 0 && status.avail_phys > 0).then_some(status.avail_phys)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn desktop_free() -> Option<u64> {
    None
}

/// The model steps that a measure times, after one that warms the caches
/// and compiles the shaders.
const MEASURE_STEPS: u64 = 4;

/// The time of a model step at the simulation grid on the CPU of this
/// device, in milliseconds: the mean of a few steps after one that warms
/// the caches. The model has no spin-up, so the build is short.
pub fn measure_cpu_ms_per_step(world: &World) -> f64 {
    let mut model = Model::new(world, SIM_GRID);
    model.run(1);
    let start = Instant::now();
    model.run(MEASURE_STEPS);
    start.elapsed().as_secs_f64() * 1000.0 / MEASURE_STEPS as f64
}

/// The time of a model step at the simulation grid on `gpu`, in
/// milliseconds, as for [`measure_cpu_ms_per_step`]. `None` if the model
/// does not start or its run ends.
pub fn measure_gpu_ms_per_step(gpu: &Gpu, world: &World) -> Option<f64> {
    let mut model = GpuModel::new(gpu, world, SIM_GRID).ok()?;
    if Stepper::run(&mut model, 1) < 1 {
        return None;
    }
    let start = Instant::now();
    if Stepper::run(&mut model, MEASURE_STEPS) < MEASURE_STEPS {
        return None;
    }
    Some(start.elapsed().as_secs_f64() * 1000.0 / MEASURE_STEPS as f64)
}

/// The hardware that runs the steps of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Cpu,
    Gpu,
}

/// The measured time of a model step at the simulation grid on the CPU
/// and, once measured, on the GPU, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    pub cpu_ms: f64,
    pub gpu_ms: Option<f64>,
}

impl Speed {
    /// The speed of a device with the CPU step only.
    pub fn cpu(ms: f64) -> Speed {
        Speed {
            cpu_ms: ms,
            gpu_ms: None,
        }
    }

    /// The time of a step of `engine`, in milliseconds. Infinite for a GPU
    /// with no measure.
    pub fn ms_per_step(&self, engine: Engine) -> f64 {
        match engine {
            Engine::Cpu => self.cpu_ms,
            Engine::Gpu => self.gpu_ms.unwrap_or(f64::INFINITY),
        }
    }

    /// The engine of a run: the faster engine whose run fits in
    /// `available`. The GPU only once it has a measure.
    pub fn engine_for(&self, available: Option<u64>) -> Engine {
        let gpu = self.ms_per_step(Engine::Gpu);
        if gpu.is_finite()
            && fits(Engine::Gpu, SIM_GRID, available)
            && (gpu < self.cpu_ms || !fits(Engine::Cpu, SIM_GRID, available))
        {
            Engine::Gpu
        } else {
            Engine::Cpu
        }
    }

    /// The time of a model year on the engine of [`Speed::engine_for`], in
    /// seconds.
    pub fn year_seconds(&self, available: Option<u64>) -> f64 {
        self.ms_per_step(self.engine_for(available)) * f64::from(STEPS_PER_YEAR) / 1000.0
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

/// The face size of the finishing grid of a new world: Fine.
pub const DEFAULT_QUALITY: usize = 128;

/// The memory of a run at the simulation grid, on the engine that needs
/// more, with the finishing step at the finishing grid of face size
/// `quality`.
pub fn finished_run_bytes(quality: usize) -> u64 {
    run_bytes(SIM_GRID).max(gpu_run_bytes(SIM_GRID))
        + crate::finish::finish_bytes(quality, SIM_GRID)
}

/// The face sizes of the quality setting whose run fits in `budget` with
/// `RESERVE` left, from [`budget`]. `None`: the fixed budget. Coarse is
/// always offered.
pub fn qualities(budget: Option<u64>) -> Vec<usize> {
    let total = budget.unwrap_or(FIXED_BUDGET);
    QUALITIES
        .into_iter()
        .filter(|&n| n == SIM_GRID || finished_run_bytes(n) + RESERVE <= total)
        .collect()
}

/// The quality of a new world: [`DEFAULT_QUALITY`], or the largest offered
/// quality below it.
pub fn default_quality(offered: &[usize]) -> usize {
    (offered.iter().copied())
        .filter(|&n| n <= DEFAULT_QUALITY)
        .max()
        .unwrap_or(SIM_GRID)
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
    fn the_app_uses_a_share_of_the_free_memory_of_a_desktop() {
        assert_eq!(desktop_share(16 << 30), 12 << 30);
        assert_eq!(desktop_share(0), 0);
        assert!(desktop_share(u64::MAX) < u64::MAX);
    }

    #[test]
    fn a_failed_read_gives_the_fixed_budget() {
        assert_eq!(parse_mem_available("MemTotal: 10 kB\n"), None);
        assert_eq!(parse_mem_available("MemAvailable: x kB\n"), None);
        assert_eq!(parse_mem_available("MemAvailable: 0 kB\n"), None);
        assert_eq!(
            parse_mem_available("MemTotal: 9 kB\nMemAvailable:   2048 kB\n"),
            Some(2 << 20)
        );
        // `None` gives the budget of 1 GB.
        assert_eq!(budget(None, 32), budget(Some(FIXED_BUDGET), 32));
    }

    #[test]
    fn the_memory_of_a_run_is_the_table_of_the_design() {
        // The table "Memory of a run" in `docs/isotherm/DESIGN.md`, in MB of
        // 2^20 bytes.
        let table = [(32, 72.11), (64, 367.79), (128, 882.56), (256, 2942.32)];
        for (n, mb) in table {
            let got = run_bytes(n) as f64 / f64::from(1 << 20);
            assert!((got - mb).abs() < 0.05, "{n}: {got:.2} MB");
        }
    }

    #[test]
    fn the_memory_of_a_finished_run_is_the_table_of_the_design() {
        // The table "Memory of a run with the finishing step" in
        // `docs/isotherm/DESIGN.md`, in MB of 2^20 bytes.
        let table = [(32, 72.1), (64, 97.0), (128, 171.2), (256, 468.1)];
        for (n, mb) in table {
            let got = finished_run_bytes(n) as f64 / f64::from(1 << 20);
            assert!((got - mb).abs() < 0.06, "{n}: {got:.2} MB");
        }
    }

    #[test]
    fn the_memory_of_a_run_grows_with_the_grid() {
        for pair in QUALITIES.windows(2) {
            assert!(run_bytes(pair[0]) < run_bytes(pair[1]));
            assert!(gpu_run_bytes(pair[0]) < gpu_run_bytes(pair[1]));
        }
    }

    #[test]
    fn the_estimate_is_close_to_the_bytes_of_a_built_model() {
        use isotherm_sim::memory::history_bytes;
        let world = World::flat("Flat", isotherm_world::Planet::earth(), 16);
        for n in [32, 64] {
            let mut model = Model::new(&world, n);
            model.run(1);
            // A world with no land has no factors of the gyres.
            let factors = isotherm_sim::gyre::factor_bytes(n);
            let built = (model.heap_bytes() + history_bytes(n) + factors) as f64;
            let ratio = built / model_bytes(n) as f64;
            assert!((0.9995..=1.0005).contains(&ratio), "{n}: {ratio:.5}");
            let snapshot = model.snapshot().heap_bytes() as f64;
            assert!(snapshot < snapshot_bytes(n) as f64, "{n}");
            assert!(snapshot > 0.5 * snapshot_bytes(n) as f64, "{n}");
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
        let table = [(32, 71.28), (64, 364.74), (128, 870.73), (256, 2895.58)];
        for (n, mb) in table {
            let got = gpu_run_bytes(n) as f64 / f64::from(1 << 20);
            assert!((got - mb).abs() < 0.05, "{n}: {got:.2} MB");
        }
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
        let ms = measure_cpu_ms_per_step(&world);
        assert!(ms > 0.0 && ms.is_finite(), "{ms}");
    }

    #[test]
    fn the_quality_setting_offers_the_grids_that_fit() {
        assert_eq!(qualities(Some(0)), vec![SIM_GRID]);
        assert_eq!(qualities(Some(u64::MAX)), QUALITIES.to_vec());
        assert_eq!(default_quality(&qualities(Some(0))), 32);
        assert_eq!(default_quality(&qualities(Some(u64::MAX))), 128);
        let fine = finished_run_bytes(128) + RESERVE;
        assert_eq!(qualities(Some(fine)), vec![32, 64, 128]);
    }

    #[test]
    fn a_year_takes_the_steps_of_a_year_at_the_measured_time() {
        let all = Some(u64::MAX);
        let speed = Speed::cpu(50.0);
        assert_eq!(speed.engine_for(all), Engine::Cpu);
        assert!((speed.year_seconds(all) - 50.0 * 360.0 / 1000.0).abs() < 1e-9);
        assert_eq!(speed.ms_per_step(Engine::Gpu), f64::INFINITY);
    }

    #[test]
    fn the_app_uses_the_gpu_only_where_it_is_faster() {
        let all = Some(u64::MAX);
        let fast = Speed {
            cpu_ms: 50.0,
            gpu_ms: Some(20.0),
        };
        assert_eq!(fast.engine_for(all), Engine::Gpu);
        assert!((fast.year_seconds(all) - 7.2).abs() < 1e-9);
        let slow = Speed {
            cpu_ms: 50.0,
            gpu_ms: Some(80.0),
        };
        assert_eq!(slow.engine_for(all), Engine::Cpu);
        // A GPU run that does not fit runs on the CPU.
        assert_eq!(fast.engine_for(Some(0)), Engine::Cpu);
    }
}
