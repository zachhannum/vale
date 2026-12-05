//! The peak of the memory of the build of the gyres, against the memory of
//! a run. The allocator counts the bytes of the whole test binary, so the
//! tests take turns.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use isotherm_sim::gyre::{self, Gyres};
use isotherm_sim::{Grid, Params, Setup};
use isotherm_world::{Planet, World};

/// An allocator that counts the live bytes and their peak.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// One test at a time counts the bytes.
static TURN: Mutex<()> = Mutex::new(());

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        PEAK.fetch_max(live, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// A world of sea at face size `n` with one square landmass of `size`
/// degrees on each side of the point at `lat` and `lon` degrees.
fn sea_with_land(n: usize, lat0: f64, lon0: f64, size: f64) -> (Grid, Setup) {
    let mut world = World::flat("Sea", Planet::earth(), 16);
    world.terrain.sea_level_m = 100.0;
    let grid = Grid::new(n);
    let mut setup = Setup::new(&world, &grid, Params::earth());
    for i in 0..grid.len() {
        let (lat, lon) = grid.lat_lon(i);
        let land = (lat.to_degrees() - lat0).abs() < size && (lon.to_degrees() - lon0).abs() < size;
        setup.land[i] = land;
        setup.sea_depth_m[i] = if land { 0.0 } else { 4000.0 };
    }
    (grid, setup)
}

/// The peak of the bytes of the build of the gyres of `grid`, over the
/// bytes before it, the bytes of the gyres, and whether they have factors.
fn build_peak(grid: &Grid, setup: &Setup) -> (u64, u64, bool) {
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let gyres = Gyres::new(grid, setup);
    let peak = (PEAK.load(Ordering::Relaxed) - before) as u64;
    (
        peak,
        gyres.heap_bytes(),
        gyres.factor_heap_bytes().is_some(),
    )
}

/// The peak of the build of the gyres of worlds of sea with one landmass,
/// and of the Earth, fits the memory of the gyres in a run, at the face
/// size `n`.
fn peaks_fit(n: usize) {
    let budget = gyre::bytes(n) + gyre::factor_bytes(n);
    let mut worlds: Vec<(String, Grid, Setup)> =
        [(0.0, 0.0, 2.0), (0.0, 0.0, 5.0), (0.0, 0.0, 20.0)]
            .into_iter()
            .map(|(lat, lon, size)| {
                let (grid, setup) = sea_with_land(n, lat, lon, size);
                (format!("land of {size}°"), grid, setup)
            })
            .collect();
    let earth = isotherm_import::earth().unwrap();
    let grid = Grid::new(n);
    let setup = Setup::new(&earth, &grid, Params::earth());
    worlds.push(("Earth".to_owned(), grid, setup));
    for (name, grid, setup) in &worlds {
        let (peak, kept, factored) = build_peak(grid, setup);
        eprintln!(
            "{n}, {name}: peak {:.1} MB, kept {:.1} MB, of {:.1} MB, factors {factored}",
            peak as f64 / 1e6,
            kept as f64 / 1e6,
            budget as f64 / 1e6
        );
        assert!(factored, "{n}, {name}");
        assert!(peak <= budget, "{n}, {name}: {peak} of {budget} bytes");
    }
}

#[test]
fn the_peak_of_the_build_of_the_gyres_fits_the_memory_of_a_run() {
    let _turn = TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    peaks_fit(32);
}

/// [`the_peak_of_the_build_of_the_gyres_fits_the_memory_of_a_run`] on the
/// grid of the gyres of 128.
#[test]
#[ignore = "manual: four factorizations at 128"]
fn manual_the_peak_of_the_build_of_the_gyres_fits_the_memory_of_a_run_at_128() {
    let _turn = TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    peaks_fit(64);
}
