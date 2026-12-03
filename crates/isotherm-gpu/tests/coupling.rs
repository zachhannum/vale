//! The coupling of the model grid and the core grid on the GPU against the
//! CPU: the reduction of the surface to the blocks, the means of the core, the
//! downscale to the model cells, and the carry. The inputs are the same, and
//! the CPU runs in f64.
//!
//! Run them with `DISPLAY=:99 cargo test -p isotherm-gpu --test coupling -- --ignored`.

#![allow(clippy::needless_range_loop)]

use std::sync::OnceLock;

use isotherm_gpu::coupling::{block, mean};
use isotherm_gpu::physics::{GpuPhysics, field, out};
use isotherm_gpu::{Gpu, GpuCoupling};
use isotherm_sim::atmos::{BANDS, Cache, Physics, TILES, sea_level_pressure};
use isotherm_sim::coupling::{CellAir, CoreMeans, Downscale, SurfaceBlocks, block_of, reduce};
use isotherm_sim::dycore::vertical::Levels;
use isotherm_sim::model::saturation;
use isotherm_sim::{Grid, Params, Setup, State, WaterState};

const L: usize = 16;

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
        eprintln!("adapter: {} ({:?})", gpu.info.name, gpu.info.backend);
        gpu
    })
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
}

/// The surface of the Earth at `n`, with sea ice, snow, soil water, and
/// canopy that differ from cell to cell.
struct Surface {
    grid: Grid,
    setup: Setup,
    state: State,
    water: WaterState,
    sun: Vec<f64>,
}

fn surface(n: usize) -> Surface {
    static WORLD: OnceLock<isotherm_world::World> = OnceLock::new();
    let world = WORLD.get_or_init(|| isotherm_import::earth().expect("the Earth preset"));
    let grid = Grid::new(n);
    let setup = Setup::new(world, &grid, Params::earth());
    let mut state = setup.initial_state(&grid);
    let mut water = setup.initial_water(&state);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut sun = vec![0.0; grid.len()];
    for i in 0..grid.len() {
        let lat = grid.lat_lon(i).0;
        sun[i] = 500.0 * lat.cos().max(0.0) * rng.range(0.8, 1.0);
        if setup.land[i] {
            state.ground[i] += rng.range(-8.0, 8.0);
            for k in 0..4 {
                state.snow[i * 4 + k] = if rng.next() < 0.4 {
                    rng.range(0.0, 120.0)
                } else {
                    0.0
                };
            }
            water.soil[i] = rng.range(0.0, 160.0);
            water.lai[i] = rng.range(0.0, 5.0);
            water.canopy[i] = rng.range(0.0, 3.0);
        } else {
            state.temperature[i] += rng.range(-3.0, 3.0);
            if lat.abs() > 1.0 && rng.next() < 0.7 {
                state.temperature[i] = 271.3;
                state.ice[i] = rng.range(0.05, 3.0);
                state.ice_fraction[i] = rng.range(0.05, 0.95);
                state.ground[i] = rng.range(250.0, 273.0);
                state.snow[i * 4] = if rng.next() < 0.5 {
                    rng.range(0.0, 40.0)
                } else {
                    0.0
                };
            } else {
                state.ice[i] = 0.0;
                state.ice_fraction[i] = 0.0;
            }
        }
    }
    Surface {
        grid,
        setup,
        state,
        water,
        sun,
    }
}

fn levels() -> Levels {
    Levels::sigma(Levels::plan_eta(L), 1.0e5)
}

struct Rig {
    core: Grid,
    physics: GpuPhysics,
    coupling: GpuCoupling,
    downscale: Downscale,
}

fn rig(s: &Surface, core_n: usize) -> Rig {
    let core = Grid::new(core_n);
    let phys = Physics::earth();
    let physics = GpuPhysics::new(gpu(), core.len(), &levels(), &phys).expect("the physics");
    let downscale = Downscale::new(&s.grid, &core, &s.setup);
    let coupling = GpuCoupling::new(gpu(), &s.grid, &core, &s.setup, &downscale, &physics, None)
        .expect("the coupling");
    Rig {
        core,
        physics,
        coupling,
        downscale,
    }
}

/// The largest difference of the values and the largest difference in the
/// units of the tolerance `abs + rel |cpu|`, over the values where `mask`.
struct Diff {
    max_abs: f64,
    max_rel: f64,
    worst: f64,
    at: usize,
}

fn compare(name: &str, gpu: &[f64], cpu: &[f64], rel: f64, abs: f64, mask: &[bool]) -> Diff {
    assert_eq!(gpu.len(), cpu.len(), "{name}");
    let mut d = Diff {
        max_abs: 0.0,
        max_rel: 0.0,
        worst: 0.0,
        at: 0,
    };
    for i in 0..gpu.len() {
        if !mask.is_empty() && !mask[i] {
            continue;
        }
        let e = (gpu[i] - cpu[i]).abs();
        d.max_abs = d.max_abs.max(e);
        d.max_rel = d.max_rel.max(e / cpu[i].abs().max(1e-30));
        let w = e / (abs + rel * cpu[i].abs());
        if w > d.worst || w.is_nan() {
            d.worst = if w.is_nan() { f64::INFINITY } else { w };
            d.at = i;
        }
    }
    eprintln!(
        "{name:>12}: max abs {:.3e}, max rel {:.3e}, {:.2} of the tolerance (rel {rel:.0e}, abs {abs:.0e})",
        d.max_abs, d.max_rel, d.worst
    );
    assert!(
        d.worst <= 1.0,
        "{name} differs at {}: gpu {} cpu {}",
        d.at,
        gpu[d.at],
        cpu[d.at]
    );
    d
}

/// The blocks that the CPU makes from the same surface.
fn cpu_blocks(s: &Surface, core: &Grid) -> SurfaceBlocks {
    let block = block_of(&s.grid, core);
    let mut blocks = SurfaceBlocks::new(core.len());
    reduce(
        &s.grid,
        core,
        &block,
        &s.setup,
        &s.state,
        &s.water,
        &s.sun,
        &mut blocks,
    );
    blocks
}

fn check_reduction(s: &Surface, core_n: usize) {
    let r = rig(s, core_n);
    r.coupling.upload_surface(&s.state, &s.water, &s.sun);
    r.coupling.up();
    let g = r.coupling.read_blocks();
    let c = cpu_blocks(s, &r.core);
    assert!(g.share.iter().all(|x| x.is_finite()));
    eprintln!("core {core_n}, model {}:", s.grid.n());
    // The fields of a tile that has no share are not read.
    let tile: Vec<bool> = c.share.iter().map(|&x| x > 0.0).collect();
    let band: Vec<bool> = tile.iter().flat_map(|&x| [x; BANDS]).collect();
    compare("share", &g.share, &c.share, 1e-6, 1e-6, &[]);
    compare("ts", &g.ts, &c.ts, 1e-6, 1e-4, &tile);
    compare("albedo", &g.albedo, &c.albedo, 1e-6, 1e-6, &band);
    compare("wetness", &g.wetness, &c.wetness, 1e-6, 1e-6, &tile);
    compare("ln z0", &g.ln_z0, &c.ln_z0, 1e-6, 1e-5, &tile);
    compare("capacity", &g.capacity, &c.capacity, 1e-6, 1e-3, &tile);
    compare("ice k", &g.ice_k, &c.ice_k, 1e-5, 1e-6, &tile);
    compare("t deep", &g.t_deep, &c.t_deep, 1e-6, 1e-4, &tile);
    compare("insolation", &g.insolation, &c.insolation, 1e-6, 1e-4, &[]);
}

#[test]
#[ignore = "gpu"]
fn the_reduction_matches_the_cpu() {
    let s = surface(64);
    check_reduction(&s, 16);
    check_reduction(&s, 32);
}

#[test]
#[ignore = "gpu"]
fn a_constant_surface_reduces_to_the_constant() {
    let mut s = surface(32);
    // All sea, no ice, one temperature, one sun.
    let n = s.grid.len();
    for i in 0..n {
        s.state.temperature[i] = 290.25;
        s.state.ice[i] = 0.0;
        s.state.ice_fraction[i] = 0.0;
        s.state.snow[i * 4..i * 4 + 4].fill(0.0);
        s.sun[i] = 321.5;
    }
    let mut setup = s.setup.clone();
    setup.land.fill(false);
    s.setup = setup;
    let r = rig(&s, 8);
    r.coupling.upload_surface(&s.state, &s.water, &s.sun);
    r.coupling.up();
    let b = r.coupling.read_blocks();
    let p = &s.setup.params;
    for c in 0..r.core.len() {
        let j = c * TILES + 1;
        assert!((b.share[j] - 1.0).abs() < 1e-6, "share {}", b.share[j]);
        assert_eq!(b.share[c * TILES], 0.0);
        assert_eq!(b.share[c * TILES + 2], 0.0);
        assert!((b.ts[j] - 290.25).abs() < 1e-4, "ts {}", b.ts[j]);
        assert!((b.t_deep[j] - 290.25).abs() < 1e-4);
        for k in 0..BANDS {
            assert!((b.albedo[j * BANDS + k] - p.albedo_sea[k]).abs() < 1e-6);
        }
        assert!((b.ln_z0[j] - p.roughness_sea_m.ln()).abs() < 1e-5);
        assert!((b.capacity[j] / p.ocean_capacity - 1.0).abs() < 1e-6);
        let sum = b.insolation[c * BANDS] + b.insolation[c * BANDS + 1];
        assert!((sum - 321.5).abs() < 3e-4, "insolation {sum}");
    }
    eprintln!("a constant surface stays constant to 1e-4 K and 1e-6 relative");
}

fn tiles_words(r: &Rig) -> Vec<f32> {
    gpu().read_f32(r.physics.buffer("tiles"), 3 * 12 * r.core.len())
}

#[test]
#[ignore = "gpu"]
fn the_blocks_reach_the_tiles_of_the_physics() {
    let s = surface(32);
    let r = rig(&s, 8);
    r.coupling.upload_surface(&s.state, &s.water, &s.sun);
    r.coupling.up();
    let from_gpu = tiles_words(&r);
    let cin_gpu = gpu().read_f32(r.physics.buffer("cin"), 8 * r.core.len());
    // The same blocks through the upload of the physics.
    let blocks = r.coupling.read_blocks();
    let tiles: Vec<[isotherm_sim::atmos::Tile; 3]> = (0..r.core.len())
        .map(|c| std::array::from_fn(|t| blocks.tile(c, t)))
        .collect();
    r.physics.set_tiles(&tiles);
    let ins: Vec<[f64; 2]> = (0..r.core.len())
        .map(|c| [blocks.insolation[2 * c], blocks.insolation[2 * c + 1]])
        .collect();
    r.physics.set_inputs(
        &vec![0.0; r.core.len()],
        &vec![0.0; r.core.len()],
        &vec![0.0; r.core.len()],
        &ins,
    );
    let from_cpu = tiles_words(&r);
    let cin_cpu = gpu().read_f32(r.physics.buffer("cin"), 8 * r.core.len());
    let n = r.core.len();
    let mut worst = 0.0f64;
    for t in 0..3 {
        for j in 0..9 {
            for c in 0..n {
                if blocks.share[c * 3 + t] <= 0.0 && j > 0 {
                    continue;
                }
                let (a, b) = (
                    from_gpu[(t * 12 + j) * n + c],
                    from_cpu[(t * 12 + j) * n + c],
                );
                let e = f64::from((a - b).abs()) / (1e-3 + 1e-5 * f64::from(b.abs()));
                worst = worst.max(e);
                assert!(e <= 1.0, "tile {t} word {j} of {c}: {a} against {b}");
            }
        }
    }
    for c in 0..n {
        for k in 4..6 {
            assert_eq!(cin_gpu[c * 8 + k], cin_cpu[c * 8 + k]);
        }
    }
    eprintln!("the tiles of the physics: worst {worst:.3} of the tolerance, insolation exact");
}

/// Means of the core that vary from cell to cell, in the ranges of the
/// column physics.
fn synthetic_means(core: &Grid, blocks: &SurfaceBlocks, seed: u64) -> CoreMeans {
    let mut rng = Rng(seed);
    let n = core.len();
    let mut m = CoreMeans::new(n);
    for c in 0..n {
        let (lat, lon) = core.lat_lon(c);
        let ps = 1.0e5 * (1.0 - 0.1 * (2.0 * lon).sin().abs()) + rng.range(-800.0, 800.0);
        m.ps[c] = ps;
        m.pressure_a[c] = ps * rng.range(0.985, 0.995);
        m.height_a[c] = rng.range(30.0, 90.0);
        m.lapse[c] = rng.range(3.0, 8.0);
        m.ta[c] = 300.0 - 45.0 * lat.sin().powi(2) + rng.range(-3.0, 3.0);
        m.rh[c] = rng.range(0.2, 0.95);
        m.slp[c] = 1.013e5 + rng.range(-1500.0, 1500.0);
        m.lw_down[c] = rng.range(150.0, 400.0);
        m.cloud[c] = rng.range(0.0, 1.1);
        m.precip[c] = if rng.next() < 0.3 {
            0.0
        } else {
            rng.range(0.0, 2e-4)
        };
        for b in 0..BANDS {
            m.sw_down[c * BANDS + b] = rng.range(-5.0, 300.0);
            m.r_up[c * BANDS + b] = rng.range(0.05, 0.35);
        }
        for a in 0..3 {
            m.wind10[c * 3 + a] = rng.range(-8.0, 8.0);
            m.stress[c * 3 + a] = rng.range(-0.2, 0.2);
        }
        for t in 0..TILES {
            let j = c * TILES + t;
            m.exchange[j] = rng.range(1e-3, 2e-2);
            m.weight_2m[j] = rng.range(0.5, 1.0);
            m.sensible[j] = rng.range(-30.0, 80.0);
            m.latent[j] = rng.range(0.0, 150.0);
            m.lw_net[j] = rng.range(20.0, 90.0);
            m.evaporation[j] = rng.range(0.0, 6e-5);
        }
        m.lw_mismatch[c] = rng.range(-3.0, 3.0);
    }
    let _ = blocks;
    m
}

fn flat3(v: &[[f64; 3]]) -> Vec<f64> {
    v.iter().flat_map(|x| x.iter().copied()).collect()
}

fn flat2(v: &[[f64; 2]]) -> Vec<f64> {
    v.iter().flat_map(|x| x.iter().copied()).collect()
}

fn check_downscale(s: &Surface, core_n: usize, seed: u64) -> (CellAir, CellAir, Rig) {
    let r = rig(s, core_n);
    let blocks = cpu_blocks(s, &r.core);
    let means = synthetic_means(&r.core, &blocks, seed);
    let area: Vec<f64> = {
        let mean_area = 4.0 * std::f64::consts::PI / s.grid.len() as f64;
        let b = r.downscale.block();
        let mut a = vec![0.0; r.core.len()];
        for i in 0..s.grid.len() {
            a[b[i] as usize] += f64::from((s.grid.area(i) / mean_area) as f32);
        }
        a
    };
    r.coupling.write_blocks(&blocks, &area);
    r.coupling.write_means(&means);
    r.coupling.upload_surface(&s.state, &s.water, &s.sun);
    r.coupling.downscale();
    let g = r.coupling.read_air();
    let mut c = CellAir::new(s.grid.len());
    r.downscale
        .apply(&s.grid, &s.setup, &blocks, &means, &mut c);
    (g, c, r)
}

#[test]
#[ignore = "gpu"]
fn the_downscale_matches_the_cpu() {
    let s = surface(64);
    for (core_n, seed) in [(16, 11), (32, 29)] {
        let (g, c, _) = check_downscale(&s, core_n, seed);
        eprintln!("core {core_n}, model 64:");
        compare("ta", &g.ta, &c.ta, 1e-6, 5e-4, &[]);
        compare("t ref", &g.t_ref, &c.t_ref, 1e-6, 5e-4, &[]);
        compare("rh", &g.rh, &c.rh, 1e-5, 1e-6, &[]);
        compare("qa", &g.qa, &c.qa, 1e-4, 1e-8, &[]);
        compare("ps", &g.ps, &c.ps, 1e-6, 0.05, &[]);
        compare("lw dn", &g.lw_dn, &c.lw_dn, 2e-5, 1e-3, &[]);
        compare("sw dn", &flat2(&g.sw_dn), &flat2(&c.sw_dn), 1e-5, 1e-3, &[]);
        compare("r up", &flat2(&g.r_up), &flat2(&c.r_up), 1e-5, 1e-6, &[]);
        compare("slp", &g.slp, &c.slp, 1e-6, 0.05, &[]);
        compare("cloud", &g.cloud, &c.cloud, 1e-5, 1e-6, &[]);
        compare("precip", &g.precip, &c.precip, 2e-5, 1e-12, &[]);
        let ex = |a: &CellAir| -> Vec<f64> { a.exchange.iter().flatten().copied().collect() };
        let w2 = |a: &CellAir| -> Vec<f64> { a.weight_2m.iter().flatten().copied().collect() };
        compare("exchange", &ex(&g), &ex(&c), 1e-5, 1e-8, &[]);
        compare("weight 2m", &w2(&g), &w2(&c), 1e-5, 1e-6, &[]);
        compare("wind", &flat3(&g.wind), &flat3(&c.wind), 1e-5, 2e-5, &[]);
        compare(
            "stress",
            &flat3(&g.stress),
            &flat3(&c.stress),
            1e-5,
            1e-6,
            &[],
        );
    }
}

#[test]
#[ignore = "gpu"]
fn the_rain_of_each_block_is_the_rain_of_the_core() {
    let s = surface(64);
    let (g, _, r) = check_downscale(&s, 16, 5);
    let means = r.coupling.read_means();
    let b = r.downscale.block();
    let mut sum = vec![0.0; r.core.len()];
    let mut area = vec![0.0; r.core.len()];
    for i in 0..s.grid.len() {
        sum[b[i] as usize] += s.grid.area(i) * g.precip[i];
        area[b[i] as usize] += s.grid.area(i);
    }
    let mut worst = 0.0f64;
    let mut dry = 0;
    for c in 0..r.core.len() {
        let want = means.precip[c];
        if want == 0.0 {
            dry += 1;
        }
        let got = sum[c] / area[c];
        let e = (got - want).abs() / want.abs().max(1e-12);
        worst = worst.max(if want == 0.0 { got.abs() * 1e6 } else { e });
    }
    eprintln!("{dry} dry blocks; the block rain differs from the core by {worst:.2e} relative");
    assert!(worst < 2e-6, "{worst}");
    assert!(g.precip.iter().all(|&x| x >= 0.0));
}

#[test]
#[ignore = "gpu"]
fn constant_means_come_down_as_the_constant() {
    let s = surface(32);
    let r = rig(&s, 8);
    let blocks = cpu_blocks(&s, &r.core);
    let mut means = CoreMeans::new(r.core.len());
    for c in 0..r.core.len() {
        means.ps[c] = 9.5e4;
        means.pressure_a[c] = 9.4e4;
        means.height_a[c] = 60.0;
        means.lapse[c] = 6.0;
        means.ta[c] = 285.0;
        means.rh[c] = 0.6;
        means.slp[c] = 1.0132e5;
        means.cloud[c] = 0.45;
        means.precip[c] = 3e-5;
        means.lw_down[c] = 300.0;
        for b in 0..BANDS {
            means.sw_down[c * BANDS + b] = 120.0;
            means.r_up[c * BANDS + b] = 0.2;
        }
        for t in 0..TILES {
            means.exchange[c * TILES + t] = 0.004;
            means.weight_2m[c * TILES + t] = 0.8;
        }
    }
    let area = vec![(s.grid.len() / r.core.len()) as f64; r.core.len()];
    r.coupling.write_blocks(&blocks, &area);
    r.coupling.write_means(&means);
    r.coupling.upload_surface(&s.state, &s.water, &s.sun);
    r.coupling.downscale();
    let a = r.coupling.read_air();
    let mut worst = [0.0f64; 6];
    for i in 0..s.grid.len() {
        worst[0] = worst[0].max((a.rh[i] - 0.6).abs());
        worst[1] = worst[1].max((a.slp[i] - 1.0132e5).abs() / 1.0132e5);
        worst[2] = worst[2].max((a.cloud[i] - 0.45).abs());
        worst[3] = worst[3].max((a.precip[i] - 3e-5).abs() / 3e-5);
        worst[4] = worst[4].max((a.sw_dn[i][0] - 120.0).abs() / 120.0);
        worst[5] = worst[5].max((a.exchange[i][1] - 0.004).abs() / 0.004);
    }
    eprintln!("constant means: worst deviations {worst:?}");
    // The 16 weights of the spline sum to 1 within a few f32 ulps.
    assert!(worst.iter().all(|&w| w < 1e-5), "{worst:?}");
}

#[test]
#[ignore = "gpu"]
fn the_carry_closes_the_energy_and_the_water_of_each_block() {
    let s = surface(64);
    let r = rig(&s, 16);
    let blocks = cpu_blocks(&s, &r.core);
    let means = synthetic_means(&r.core, &blocks, 77);
    let n = s.grid.len();
    let mut rng = Rng(4242);
    let flux: Vec<f64> = (0..n).map(|_| rng.range(-80.0, 160.0)).collect();
    let evap: Vec<f64> = (0..n).map(|_| rng.range(0.0, 8e-5)).collect();
    let dt = 3.6e3 * 6.0;
    r.coupling.write_blocks(&blocks, &vec![0.0; r.core.len()]);
    r.coupling.write_means(&means);
    r.coupling.upload_surface(&s.state, &s.water, &s.sun);
    r.coupling.set_cell_fluxes(&flux, &evap);
    r.coupling.set_step(dt, 1.0);
    r.coupling.run(&["carry_blocks"]);
    let g = r.coupling.read_blocks();
    // The CPU carry, and the budget of each block in f64 from the inputs that
    // the GPU has (the areas and the fluxes rounded to f32).
    let mean_area = 4.0 * std::f64::consts::PI / n as f64;
    let b = r.downscale.block();
    let (mut worst_cpu, mut worst_close) = ([0.0f64; 2], [0.0f64; 2]);
    let mut model = vec![[0.0; 2]; r.core.len()];
    let mut gross = vec![[0.0; 2]; r.core.len()];
    let mut ba = vec![0.0; r.core.len()];
    for i in 0..n {
        let c = b[i] as usize;
        let a = f64::from((s.grid.area(i) / mean_area) as f32);
        ba[c] += a;
        model[c][0] += a * f64::from(flux[i] as f32);
        model[c][1] += a * f64::from(evap[i] as f32);
        gross[c][0] += a * f64::from(flux[i] as f32).abs();
        gross[c][1] += a * f64::from(evap[i] as f32).abs();
    }
    for c in 0..r.core.len() {
        let (mut cf, mut ce) = (-f64::from(means.lw_mismatch[c] as f32), 0.0);
        for t in 0..TILES {
            let j = c * TILES + t;
            let sh = blocks.share[j];
            cf += sh
                * (f64::from(means.sensible[j] as f32) + f64::from(means.latent[j] as f32)
                    - f64::from(means.lw_net[j] as f32));
            ce += sh * f64::from(means.evaporation[j] as f32);
        }
        let want = [
            dt * (model[c][0] / ba[c] - cf),
            dt * (model[c][1] / ba[c] - ce),
        ];
        let got = [g.carry_e[c], g.carry_w[c]];
        // The closure: what the cells gave, less what the core gave and the
        // carry, is 0 in each block.
        for k in 0..2 {
            let scale = dt * gross[c][k] / ba[c];
            worst_close[k] = worst_close[k].max((got[k] - want[k]).abs() / scale);
            // The budget in J/m² of the block with the carry.
            let model_total = dt * model[c][k];
            let core_total = ba[c] * (dt * [cf, ce][k] + got[k]);
            worst_cpu[k] = worst_cpu[k].max((model_total - core_total).abs() / (dt * gross[c][k]));
        }
    }
    eprintln!(
        "carry: energy {:.2e}, water {:.2e} of the gross flux of the block; the budget closes to {:.2e} and {:.2e}",
        worst_close[0], worst_close[1], worst_cpu[0], worst_cpu[1]
    );
    assert!(worst_close.iter().all(|&x| x < 1e-6));
    assert!(worst_cpu.iter().all(|&x| x < 1e-6));
    // Against the CPU formula in f64 with the f64 inputs.
    let mut sum = vec![[0.0; 2]; r.core.len()];
    let mut area = vec![0.0; r.core.len()];
    for i in 0..n {
        let c = b[i] as usize;
        sum[c][0] += s.grid.area(i) * flux[i];
        sum[c][1] += s.grid.area(i) * evap[i];
        area[c] += s.grid.area(i);
    }
    let mut worst = [0.0f64; 2];
    for c in 0..r.core.len() {
        let (mut cf, mut ce) = (-means.lw_mismatch[c], 0.0);
        for t in 0..TILES {
            let j = c * TILES + t;
            cf += blocks.share[j] * (means.sensible[j] + means.latent[j] - means.lw_net[j]);
            ce += blocks.share[j] * means.evaporation[j];
        }
        let e = dt * (sum[c][0] - area[c] * cf) / area[c];
        let w = dt * (sum[c][1] - area[c] * ce) / area[c];
        worst[0] = worst[0].max((g.carry_e[c] - e).abs() / (dt * gross[c][0] / ba[c]));
        worst[1] = worst[1].max((g.carry_w[c] - w).abs() / (dt * gross[c][1] / ba[c]));
    }
    eprintln!("against the f64 CPU carry: {worst:?} of the gross flux");
    assert!(worst.iter().all(|&x| x < 1e-5));
}

/// The columns of a core of `n` cells at rest-ish states with winds, the
/// tiles of the surface, and one step of the physics.
#[test]
#[ignore = "gpu"]
fn the_means_of_the_physics_outputs_are_what_the_cpu_adds() {
    let s = surface(32);
    let r = rig(&s, 8);
    let n = r.core.len();
    let vert = levels();
    let mut rng = Rng(99);
    let mut ps = vec![0.0; n];
    let mut t = Vec::new();
    let mut q = Vec::new();
    let mut w = Vec::new();
    let mut phi = vec![0.0; n];
    for c in 0..n {
        let lat = r.core.lat_lon(c).0;
        ps[c] = 1.0e5 + rng.range(-1500.0, 1500.0);
        phi[c] = if rng.next() < 0.3 {
            rng.range(0.0, 30_000.0)
        } else {
            0.0
        };
        let ts = 300.0 - 50.0 * lat.sin().powi(2) + rng.range(-3.0, 3.0);
        for k in 0..L {
            let p = 0.5 * (vert.half(k, ps[c]) + vert.half(k + 1, ps[c]));
            let tk = (ts * (p / ps[c]).powf(0.19)).max(205.0);
            t.push(tk);
            q.push(saturation(tk, p).0 * rng.range(0.1, 0.8) * (p / ps[c]).powi(3));
            w.push([
                rng.range(-12.0, 12.0),
                rng.range(-12.0, 12.0),
                rng.range(-3.0, 3.0),
            ]);
        }
    }
    r.physics.set_columns(&ps, &t, &q, &w);
    r.physics
        .set_inputs(&phi, &vec![30.0; n], &vec![1.5; n], &vec![[0.0, 0.0]; n]);
    r.physics.set_cache(&vec![Cache::new(L); n]);
    r.coupling.upload_surface(&s.state, &s.water, &s.sun);
    r.coupling.up();
    let dt = 1800.0;
    r.physics.step(dt, true);
    // Two blocks of the same outputs with half the weight each.
    r.coupling.set_step(dt, 0.5);
    r.coupling
        .run(&["means_clear", "means_add", "means_add", "means_finish"]);
    let got = r.coupling.read_means();

    // What the CPU adds, from the outputs of the physics.
    let o = r.physics.read_out();
    let st = |i: usize, k: usize| f64::from(o[i * out::STRIDE + k]);
    let raw = gpu().read_f32(r.physics.buffer("tiles"), 3 * 12 * n);
    let tile = |t: usize, j: usize, c: usize| f64::from(raw[(t * 12 + j) * n + c]);
    let psg = gpu().read_f32(r.physics.buffer("ps"), n);
    let pfull = r.physics.read_scratch(field::P_FULL);
    let g = r.physics.constants().g;
    let mut want = CoreMeans::new(n);
    for c in 0..n {
        let p_a = f64::from(pfull[c * (L + 1) + L - 1]);
        let p_s = f64::from(psg[c]);
        let t_a = st(c, out::T_A);
        let q_a = st(c, out::Q_A);
        let wind = [
            st(c, out::WIND_A),
            st(c, out::WIND_A + 1),
            st(c, out::WIND_A + 2),
        ];
        let z_a = st(c, out::Z_A);
        let qs = saturation(t_a, p_a).0;
        want.ta[c] = t_a;
        want.rh[c] = q_a / qs;
        want.qa[c] = q_a;
        want.ps[c] = p_s;
        want.slp[c] = sea_level_pressure(p_s, phi[c], g, t_a, p_a);
        want.height_a[c] = z_a;
        want.pressure_a[c] = p_a;
        want.speed[c] = (wind[0].powi(2) + wind[1].powi(2) + wind[2].powi(2)).sqrt();
        let mut f10 = 0.0;
        for k in 0..TILES {
            let base = out::TILE + k * out::TILE_STRIDE;
            let j = c * TILES + k;
            want.sensible[j] = st(c, base);
            want.latent[j] = st(c, base + 1);
            want.evaporation[j] = st(c, base + 2);
            want.lw_net[j] = st(c, base + 3);
            want.conduction[j] = st(c, base + 4);
            want.exchange[j] = st(c, base + 8);
            want.ts_end[j] = tile(k, 1, c);
            if tile(k, 0, c) > 0.0 {
                let z0 = tile(k, 3, c);
                f10 +=
                    tile(k, 0, c) * ((10.0 / z0).ln() / (z_a.max(10.0) / z0).ln()).clamp(0.0, 1.0);
                want.weight_2m[j] =
                    (((2.0 + z0) / z0).ln() / ((z_a + z0) / z0).ln()).clamp(0.0, 1.0);
            }
        }
        for a in 0..3 {
            want.wind10[c * 3 + a] = wind[a] * f10;
            want.stress[c * 3 + a] = st(c, out::STRESS + a) + st(c, out::ORO_STRESS + a);
        }
        want.precip[c] = st(c, out::PRECIP_CONV) + st(c, out::PRECIP_LS);
        want.precip_conv[c] = st(c, out::PRECIP_CONV);
        want.cloud[c] = st(c, out::COVER);
        for b in 0..BANDS {
            want.sw_down[c * BANDS + b] = st(c, out::SW_DOWN + b);
            want.r_up[c * BANDS + b] = st(c, out::REFLECTANCE + b);
        }
        want.lw_down[c] = st(c, out::LW_DOWN);
        want.lapse[c] = st(c, out::LAPSE);
        want.olr[c] = st(c, out::OLR);
        want.sw_air[c] = st(c, out::SW_AIR);
        want.sw_reflected[c] = st(c, out::SW_REFLECTED);
        want.lw_mismatch[c] = st(c, out::LW_MISMATCH);
        want.ke_heating[c] = st(c, out::KE_HEATING);
    }
    let pairs: [(&str, &Vec<f64>, &Vec<f64>); 30] = [
        ("ta", &got.ta, &want.ta),
        ("rh", &got.rh, &want.rh),
        ("qa", &got.qa, &want.qa),
        ("ps", &got.ps, &want.ps),
        ("slp", &got.slp, &want.slp),
        ("speed", &got.speed, &want.speed),
        ("wind10", &got.wind10, &want.wind10),
        ("stress", &got.stress, &want.stress),
        ("exchange", &got.exchange, &want.exchange),
        ("weight 2m", &got.weight_2m, &want.weight_2m),
        ("precip", &got.precip, &want.precip),
        ("precip conv", &got.precip_conv, &want.precip_conv),
        ("cloud", &got.cloud, &want.cloud),
        ("sw down", &got.sw_down, &want.sw_down),
        ("r up", &got.r_up, &want.r_up),
        ("lw down", &got.lw_down, &want.lw_down),
        ("lapse", &got.lapse, &want.lapse),
        ("sensible", &got.sensible, &want.sensible),
        ("latent", &got.latent, &want.latent),
        ("lw net", &got.lw_net, &want.lw_net),
        ("conduction", &got.conduction, &want.conduction),
        ("evaporation", &got.evaporation, &want.evaporation),
        ("ts end", &got.ts_end, &want.ts_end),
        ("olr", &got.olr, &want.olr),
        ("sw air", &got.sw_air, &want.sw_air),
        ("sw reflected", &got.sw_reflected, &want.sw_reflected),
        ("lw mismatch", &got.lw_mismatch, &want.lw_mismatch),
        ("ke heating", &got.ke_heating, &want.ke_heating),
        ("height a", &got.height_a, &want.height_a),
        ("pressure a", &got.pressure_a, &want.pressure_a),
    ];
    for (name, g, w) in pairs {
        // The CPU formula in f64 on f32 outputs; the means are f32 sums.
        let scale = w.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        compare(name, g, w, 1e-5, 1e-5 * scale + 1e-12, &[]);
    }
    let _ = (block::SHARE, mean::TA, TILES);
}
