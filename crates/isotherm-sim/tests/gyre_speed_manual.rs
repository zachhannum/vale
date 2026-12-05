//! The time and the memory of a solve of the gyres of the Earth at each grid
//! size, with the LU factors and with BiCGSTAB. Run it with
//! `cargo test --release -p isotherm-sim --test gyre_speed_manual -- --ignored --nocapture`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use isotherm_sim::STEPS_PER_YEAR;
use isotherm_sim::gyre::Gyres;
use isotherm_sim::preview::PreviewModel;

/// An allocator that counts the live bytes and their peak.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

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

/// The live bytes of the heap, in MB.
fn live_mb() -> f64 {
    LIVE.load(Ordering::Relaxed) as f64 / 1e6
}

#[test]
#[ignore = "manual"]
fn manual_gyre_solve_times() {
    let sizes: Vec<usize> = std::env::var("ISOTHERM_SIZES")
        .map(|s| s.split(',').map(|n| n.parse().unwrap()).collect())
        .unwrap_or(vec![32, 64, 128]);
    let iterative = std::env::var("ISOTHERM_BICGSTAB").is_ok();
    let world = isotherm_import::earth().unwrap();
    for n in sizes {
        let mut model = PreviewModel::new(&world, n);
        model.run(u64::from(STEPS_PER_YEAR) / 6);
        let one = model.circulation().stress().to_vec();
        model.run(u64::from(STEPS_PER_YEAR) / 12);
        let two = model.circulation().stress().to_vec();
        let (grid, setup) = (model.grid(), model.setup());
        let before = live_mb();
        PEAK.store(LIVE.load(Ordering::Relaxed), Ordering::Relaxed);
        let start = Instant::now();
        let mut lu = Gyres::new(grid, setup);
        let build = start.elapsed().as_secs_f64();
        let memory = live_mb() - before;
        let peak = PEAK.load(Ordering::Relaxed) as f64 / 1e6 - before;
        let heap = lu.heap_bytes() as f64 / 1e6;
        let start = Instant::now();
        lu.solve(grid, setup, &one);
        lu.solve(grid, setup, &two);
        let solve = start.elapsed().as_secs_f64() / 2.0;
        let mut transport = vec![[0.0; 4]; grid.len()];
        let start = Instant::now();
        lu.edge_transport(grid, setup, &mut transport);
        let edges = start.elapsed().as_secs_f64();
        eprintln!(
            "n = {n}, gyres {}: build {build:.3} s ({memory:.1} MB, peak {peak:.1} MB, heap_bytes {heap:.1} MB), solve {solve:.4} s, edge transport {edges:.3} s",
            lu.grid().n()
        );
        if iterative {
            let mut it = Gyres::new(grid, setup);
            it.use_bicgstab();
            let start = Instant::now();
            it.solve(grid, setup, &one);
            let cold = start.elapsed().as_secs_f64();
            let cold_it = it.iterations();
            let start = Instant::now();
            it.solve(grid, setup, &two);
            let warm = start.elapsed().as_secs_f64();
            let (a, b) = (lu.streamfunction(), it.streamfunction());
            let rms = |v: &mut dyn Iterator<Item = f64>| {
                let (s, c) = v.fold((0.0, 0.0), |(s, c), x| (s + x * x, c + 1.0));
                (s / c).sqrt()
            };
            let diff = rms(&mut a.iter().zip(b).map(|(x, y)| x - y));
            let size = rms(&mut b.iter().copied());
            eprintln!(
                "  BiCGSTAB cold {cold:.3} s, {cold_it} it; warm {warm:.3} s, {} it; RMS difference {:.2e} of {size:.3e}",
                it.iterations(),
                diff / size
            );
        }
    }
}

/// The seconds of a model year of the Earth with the SD air on the CPU at
/// each grid size, after one month of spin-up.
#[test]
#[ignore = "manual"]
fn manual_sd_year_times() {
    let sizes: Vec<usize> = std::env::var("ISOTHERM_SIZES")
        .map(|s| s.split(',').map(|n| n.parse().unwrap()).collect())
        .unwrap_or(vec![32, 64, 128]);
    let world = isotherm_import::earth().unwrap();
    for n in sizes {
        let mut model = PreviewModel::new(&world, n);
        model.run(u64::from(STEPS_PER_YEAR) / 12);
        let start = Instant::now();
        model.run(u64::from(STEPS_PER_YEAR));
        eprintln!(
            "n = {n}: {:.1} s per model year",
            start.elapsed().as_secs_f64()
        );
    }
}

/// The bytes of the gyres of worlds of sea with one landmass, over the
/// allowance of the factors.
#[test]
#[ignore = "manual"]
fn manual_sea_world_factor_bytes() {
    use isotherm_sim::{Grid, Params, Setup};
    use isotherm_world::{Planet, World};
    let sizes: Vec<usize> = std::env::var("ISOTHERM_SIZES")
        .map(|s| s.split(',').map(|n| n.parse().unwrap()).collect())
        .unwrap_or(vec![32, 64]);
    for n in sizes {
        let mut world = World::flat("Sea", Planet::earth(), 16);
        world.terrain.sea_level_m = 100.0;
        let grid = Grid::new(n);
        for (lat0, lon0, size) in [
            (0.0, 0.0, 1.0),
            (0.0, 0.0, 5.0),
            (0.0, 0.0, 20.0),
            (45.0, 0.0, 3.0),
            (85.0, 0.0, 3.0),
        ] {
            let mut setup = Setup::new(&world, &grid, Params::earth());
            for i in 0..grid.len() {
                let (lat, lon) = grid.lat_lon(i);
                let land = (lat.to_degrees() - lat0).abs() < size
                    && (lon.to_degrees() - lon0).abs() < size;
                setup.land[i] = land;
                setup.sea_depth_m[i] = if land { 0.0 } else { 4000.0 };
            }
            let gyres = Gyres::new(&grid, &setup);
            let empty = {
                let mut g = Gyres::new(&grid, &setup);
                g.use_bicgstab();
                g.heap_bytes()
            };
            // The buffers of BiCGSTAB: 7 of one f64 for each cell. One
            // landmass has no unknown of an island.
            let bicgstab = 7 * 8 * gyres.streamfunction().len() as u64;
            let factors = gyres.heap_bytes() + bicgstab - empty;
            let allowance = isotherm_sim::gyre::factor_bytes(n);
            let m = gyres.grid().n();
            eprintln!(
                "n = {n}, m = {m}, land at {lat0}° size {size}°: factors {:.1} MB, allowance {:.1} MB, {:.1} log2 m bytes per cell",
                factors as f64 / 1e6,
                allowance as f64 / 1e6,
                factors as f64 / (6 * m * m) as f64 / f64::from(m.ilog2())
            );
        }
    }
}
