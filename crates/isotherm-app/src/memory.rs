//! The grid sizes that fit in the memory that the system gives the app, and
//! that the device runs fast enough.

use std::time::Instant;

use isotherm_fields::cells;
use isotherm_gpu::{Gpu, GpuModel};
use isotherm_sim::memory::{ledger_bytes, run_model_bytes, run_snapshot_bytes, setup_bytes};
use isotherm_sim::ops::Stencil;
use isotherm_sim::{AirKind, Fine, Grid, Model, STEPS_PER_YEAR, Stepper};
use isotherm_world::World;
pub use vale_shell::memory::set_test_available;

/// The face sizes of the quality setting.
pub const QUALITIES: [usize; 4] = [32, 64, 128, 256];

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

/// The longest time of a model year that the quality setting offers, in
/// seconds.
pub const YEAR_LIMIT_S: f64 = 180.0;

/// The time of a core step at face sizes 64, 128, and 256, relative to 64,
/// as a desktop CPU measures it.
pub const STEP_FACTORS: [f64; 3] = [1.0, 5.9, 35.9];

/// The time of a core step at face size `n` on the CPU, in milliseconds,
/// from the time of a step at 64. Infinite below 64 and outside
/// [`QUALITIES`].
pub fn core_ms_per_step(ms_per_step_64: f64, face_size: usize) -> f64 {
    QUALITIES[1..]
        .iter()
        .position(|&n| n == face_size)
        .map_or(f64::INFINITY, |i| ms_per_step_64 * STEP_FACTORS[i])
}

/// The steps of the core in a model day of a settled Earth run for each
/// cell along a face of the core. The runs of the Earth preset on the GTX
/// 1080 took 71 to 81 steps at a core of 16 and 132 to 152 at a core of 32.
pub const SETTLED_CORE_STEPS_PER_DAY_PER_CELL: f64 = 4.5;

/// The model steps that a measure times, after one that warms the caches
/// and compiles the shaders.
const MEASURE_STEPS: u64 = 4;

/// The time of a model step of a settled run, in milliseconds, from the
/// time of the steps of an air at rest. The steps of the core set the time
/// of a step, so the time scales with their ratio.
fn settled_ms(ms: f64, core_steps: f64, core_n: usize, step_days: f64) -> f64 {
    let settled = SETTLED_CORE_STEPS_PER_DAY_PER_CELL * core_n as f64 * step_days;
    ms * settled / core_steps.max(1.0)
}

/// The core of the CPU measure of the core. A core of 16 costs a fraction
/// of a core of 32 and has the same code.
const CPU_MEASURE_CORE: usize = 16;

/// The face size of the CPU measure of the core, the smallest one with the
/// core.
const CORE_MEASURE_FACE: usize = AirKind::CORE_FROM;

/// The time of a settled model year at a core of 32 over the time at a
/// core of 16, on the CPU: 1,000 to 1,400 s and 210 to 240 s.
const CORE_32_OVER_16: f64 = 5.3;

/// The time of a settled step over the time of a step of the air at rest,
/// for the same steps of the core, on the CPU. The air at rest has no
/// storms, so its physics costs less. A settled year at a core of 16 took
/// 210 to 240 s, and the scaled steps of the air at rest gave 90 s.
const CPU_SETTLED_OVER_REST: f64 = 2.4;

/// The model steps of the CPU measure after one that warms the caches.
const CPU_MEASURE_STEPS: u64 = 2;

/// The time of a step of the preview at 32 on this device, in
/// milliseconds: the mean of a few steps after one that warms the caches.
/// The preview has no spin-up, so the build is short.
pub fn measure_preview_ms_per_step(world: &World) -> f64 {
    let mut model = Model::new(world, QUALITIES[0]);
    model.run(1);
    let start = Instant::now();
    model.run(CPU_MEASURE_STEPS);
    start.elapsed().as_secs_f64() * 1000.0 / CPU_MEASURE_STEPS as f64
}

/// The time of a step of a settled run of the core at 64 on this device,
/// in milliseconds: the mean of a few steps of the air at rest on a core of
/// 16, scaled by the ratio of the steps of the core, and by the ratio of a
/// core of 32 to a core of 16. The model has no spin-up.
pub fn measure_ms_per_step(world: &World) -> f64 {
    let mut model = Model::unspun(world, CORE_MEASURE_FACE, CPU_MEASURE_CORE);
    model.run(1);
    let (mut core_steps, start) = (0.0, Instant::now());
    for _ in 0..CPU_MEASURE_STEPS {
        model.run(1);
        core_steps += model.core_steps() as f64;
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / CPU_MEASURE_STEPS as f64;
    let step_days = model.setup().dt / 86_400.0;
    let core_steps = core_steps / CPU_MEASURE_STEPS as f64;
    CPU_SETTLED_OVER_REST
        * CORE_32_OVER_16
        * settled_ms(ms, core_steps, CPU_MEASURE_CORE, step_days)
}

/// The time of a step of a settled run of the GPU model at face size `n` on
/// `gpu`, in milliseconds, from a few steps of the air at rest as for
/// [`measure_ms_per_step`]. `None` if the model does not start or its run
/// ends.
pub fn measure_gpu_ms_per_step(gpu: &Gpu, world: &World, face_size: usize) -> Option<f64> {
    let mut model = GpuModel::unspun(gpu, world, face_size).ok()?;
    if Stepper::run(&mut model, 1) < 1 {
        return None;
    }
    let (mut core_steps, start) = (0.0, Instant::now());
    for _ in 0..MEASURE_STEPS {
        if Stepper::run(&mut model, 1) < 1 {
            return None;
        }
        core_steps += model.core_steps() as f64;
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / MEASURE_STEPS as f64;
    let step_days = model.setup().dt / 86_400.0;
    let core_n = isotherm_sim::atmos::default_core(face_size);
    Some(settled_ms(
        ms,
        core_steps / MEASURE_STEPS as f64,
        core_n,
        step_days,
    ))
}

/// The measured time of a GPU step of the core at 64 and 128, in
/// milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuSpeed {
    pub ms_64: f64,
    pub ms_128: f64,
}

impl GpuSpeed {
    /// Measures the GPU step at 64 and 128.
    pub fn measure(gpu: &Gpu, world: &World) -> Option<GpuSpeed> {
        Some(GpuSpeed {
            ms_64: measure_gpu_ms_per_step(gpu, world, 64)?,
            ms_128: measure_gpu_ms_per_step(gpu, world, 128)?,
        })
    }

    /// The time of a step at face size `n`: a fixed time for the
    /// dispatches and a time for each cell, through the two measured
    /// points.
    pub fn ms(&self, face_size: usize) -> f64 {
        let (c64, c128) = (cells(64) as f64, cells(128) as f64);
        let per_cell = ((self.ms_128 - self.ms_64) / (c128 - c64)).max(0.0);
        let fixed = self.ms_64 - per_cell * c64;
        fixed + per_cell * cells(face_size) as f64
    }
}

/// The hardware that runs the steps of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Cpu,
    Gpu,
}

/// The measured speed of the CPU steps and, once measured, the GPU step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    /// The time of a step of the preview at 32, in milliseconds.
    pub cpu_ms_32: f64,
    /// The time of a step of the core at 64 on the CPU, in milliseconds.
    pub cpu_ms_64: f64,
    pub gpu: Option<GpuSpeed>,
}

impl Speed {
    /// The speed of a device with the CPU steps only.
    pub fn cpu(ms_32: f64, ms_64: f64) -> Speed {
        Speed {
            cpu_ms_32: ms_32,
            cpu_ms_64: ms_64,
            gpu: None,
        }
    }

    /// The time of a step of `engine` at face size `n`, in milliseconds.
    /// The preview runs on the CPU on both engines. Infinite for a GPU with
    /// no measure, or a size outside [`QUALITIES`] on the CPU.
    pub fn ms_per_step(&self, engine: Engine, face_size: usize) -> f64 {
        if AirKind::for_face_size(face_size) == AirKind::Preview {
            return self.cpu_ms_32;
        }
        match (engine, self.gpu) {
            (Engine::Cpu, _) => core_ms_per_step(self.cpu_ms_64, face_size),
            (Engine::Gpu, Some(gpu)) => gpu.ms(face_size),
            (Engine::Gpu, None) => f64::INFINITY,
        }
    }

    /// The engine of a run at face size `n`: the faster engine whose run
    /// fits in `available`. The CPU for the preview, and the GPU only once
    /// it has a measure.
    pub fn engine_for(&self, face_size: usize, available: Option<u64>) -> Engine {
        let gpu = self.ms_per_step(Engine::Gpu, face_size);
        if AirKind::for_face_size(face_size) == AirKind::Core
            && self.gpu.is_some()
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
    run_model_bytes(face_size) + run_snapshot_bytes(face_size) + Fine::grid_bytes(face_size)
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
    kept + run_snapshot_bytes(face_size).max(start)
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
            assert!(run_bytes(n) >= run_model_bytes(n) + run_snapshot_bytes(n));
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
    fn the_app_uses_a_share_of_the_free_memory_of_a_desktop() {
        assert_eq!(desktop_share(16 << 30), 12 << 30);
        assert_eq!(desktop_share(0), 0);
        assert!(desktop_share(u64::MAX) < u64::MAX);
        // 16 GB free: 12 GB for the app. A fast CPU offers 256.
        let memory = Some(desktop_share(16 << 30));
        assert_eq!(offered(memory), QUALITIES.to_vec());
        assert_eq!(
            qualities(memory, Some(&Speed::cpu(0.3, 1.5))),
            QUALITIES.to_vec()
        );
        // 2 GB free: 1.5 GB, so 128 and not 256.
        assert_eq!(offered(Some(desktop_share(2 << 30))), vec![32, 64, 128]);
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
        assert_eq!(offered(None), vec![32, 64, 128]);
    }

    #[test]
    fn the_memory_of_a_run_is_the_table_of_the_design() {
        // The table "Memory of a run" in `docs/isotherm/DESIGN.md`, in MB of
        // 2^20 bytes.
        let table = [(32, 53.92), (64, 299.92), (128, 758.30), (256, 2592.92)];
        for (n, mb) in table {
            let got = run_bytes(n) as f64 / f64::from(1 << 20);
            assert!((got - mb).abs() < 0.05, "{n}: {got:.2} MB");
        }
    }

    #[test]
    fn the_memory_of_a_run_grows_with_the_grid() {
        for pair in QUALITIES.windows(2) {
            assert!(run_bytes(pair[0]) < run_bytes(pair[1]));
            assert!(gpu_run_bytes(pair[0]) < gpu_run_bytes(pair[1]));
        }
        // The core grid is capped, so from 64 the memory grows with the
        // cells of the model grid, a little less than four times for each
        // step of the face size.
        for pair in QUALITIES[1..].windows(2) {
            let ratio = run_bytes(pair[1]) as f64 / run_bytes(pair[0]) as f64;
            assert!((2.5..4.1).contains(&ratio), "{pair:?}: {ratio:.2}");
        }
        // The preview of 32 has its own memory, not the core's.
        assert_eq!(
            run_model_bytes(32),
            isotherm_sim::memory::preview_model_bytes(32)
        );
        assert_eq!(run_model_bytes(64), isotherm_sim::memory::model_bytes(64));
    }

    #[test]
    fn the_estimate_is_close_to_the_bytes_of_a_built_model() {
        use isotherm_sim::memory::history_bytes;
        let world = World::flat("Flat", isotherm_world::Planet::earth(), 16);
        for n in [32, 64] {
            let mut model = Model::new(&world, n);
            model.run(1);
            let kind = AirKind::for_face_size(n);
            assert_eq!(model.air_kind(), kind);
            // A world with no land has no factors of the gyres.
            let factors = isotherm_sim::gyre::factor_bytes(n);
            let built = (model.heap_bytes() + history_bytes(n) + factors) as f64;
            let ratio = built / run_model_bytes(n) as f64;
            assert!((0.9..=1.1).contains(&ratio), "{n}: {ratio:.3}");
            let snapshot = model.snapshot().heap_bytes() as f64;
            assert!(snapshot < run_snapshot_bytes(n) as f64, "{n}");
            assert!(snapshot > 0.5 * run_snapshot_bytes(n) as f64, "{n}");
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
        let table = [(32, 51.33), (64, 290.01), (128, 740.73), (256, 2544.69)];
        for (n, mb) in table {
            let got = gpu_run_bytes(n) as f64 / f64::from(1 << 20);
            assert!((got - mb).abs() < 0.05, "{n}: {got:.2} MB");
        }
    }

    #[test]
    fn the_quality_setting_offers_the_grids_that_run_a_year_in_a_minute() {
        // 4 ms per step: a year takes 1.4 s at 32, 7.3 s at 64, 43 s at 128,
        // and 264 s at 256.
        let all = Some(u64::MAX);
        let cpu = |ms| Some(Speed::cpu(ms, ms * 5.0));
        assert_eq!(qualities(all, cpu(4.0).as_ref()), vec![32, 64, 128]);
        assert_eq!(qualities(all, cpu(0.3).as_ref()), QUALITIES.to_vec());
        assert_eq!(qualities(all, cpu(1000.0).as_ref()), vec![32]);
        assert_eq!(qualities(all, None), vec![32]);
        // The memory still limits the grids of a fast device.
        assert_eq!(qualities(Some(0), cpu(0.1).as_ref()), vec![32]);
        assert!((core_ms_per_step(20.0, 128) - 118.0).abs() < 1e-9);
        assert!(core_ms_per_step(20.0, 32).is_infinite());
        assert_eq!(default_quality(&qualities(None, None)), 32);
    }

    /// A GPU of llvmpipe: 12 ms at 64 and 51 ms at 128, so 207 ms at 256.
    const LLVMPIPE: GpuSpeed = GpuSpeed {
        ms_64: 12.0,
        ms_128: 51.0,
    };

    #[test]
    fn the_gpu_time_is_a_fixed_time_and_a_time_for_each_cell() {
        assert!((LLVMPIPE.ms(64) - 12.0).abs() < 1e-9);
        assert!((LLVMPIPE.ms(128) - 51.0).abs() < 1e-9);
        assert!(
            (LLVMPIPE.ms(256) - 207.0).abs() < 1e-9,
            "{}",
            LLVMPIPE.ms(256)
        );
        assert!(LLVMPIPE.ms(96) > 12.0 && LLVMPIPE.ms(96) < 51.0);
        // A faster large grid does not give a negative time for each cell.
        let flat = GpuSpeed {
            ms_64: 10.0,
            ms_128: 9.0,
        };
        assert_eq!(flat.ms(256), 10.0);
    }

    #[test]
    fn the_app_uses_the_gpu_only_where_it_is_faster() {
        let all = Some(u64::MAX);
        // A CPU of 4 ms at 32: 4, 20.4, 120, and 732 ms a step.
        let speed = Speed {
            cpu_ms_32: 4.0,
            cpu_ms_64: 20.0,
            gpu: Some(LLVMPIPE),
        };
        assert_eq!(speed.engine_for(32, all), Engine::Cpu);
        assert_eq!(speed.engine_for(64, all), Engine::Gpu);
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
            cpu_ms_64: 20.0,
            gpu: Some(GpuSpeed {
                ms_64: 100.0,
                ms_128: 4000.0,
            }),
        };
        let none = Speed::cpu(4.0, 20.0);
        for n in QUALITIES {
            assert_eq!(slow.engine_for(n, all), Engine::Cpu);
            assert_eq!(none.engine_for(n, all), Engine::Cpu);
        }
        // A faster GPU whose run does not fit is not used.
        let fast = Speed {
            cpu_ms_32: 4.0,
            cpu_ms_64: 20.0,
            gpu: Some(GpuSpeed {
                ms_64: 1.0,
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
        let cpu = Speed::cpu(4.0, 20.0);
        assert_eq!(qualities(all, Some(&cpu)), vec![32, 64, 128]);
        // 520 ms a step at 256: a year takes 187 s.
        let slow_gpu = Speed {
            gpu: Some(GpuSpeed {
                ms_64: 30.0,
                ms_128: 128.0,
            }),
            ..cpu
        };
        assert!(slow_gpu.year_seconds(256, all) > YEAR_LIMIT_S);
        assert_eq!(qualities(all, Some(&slow_gpu)), vec![32, 64, 128]);
        let fast = Speed {
            gpu: Some(GpuSpeed {
                ms_64: 5.0,
                ms_128: 25.0,
            }),
            ..cpu
        };
        assert!(fast.year_seconds(256, all) <= YEAR_LIMIT_S);
        assert_eq!(qualities(all, Some(&fast)), QUALITIES.to_vec());
        // The GPU does not take away a grid that the CPU runs.
        let slow = Speed {
            gpu: Some(GpuSpeed {
                ms_64: 100.0,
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
            let floor = GpuModel::bytes(n) + ledger_bytes(n) + run_snapshot_bytes(n);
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
