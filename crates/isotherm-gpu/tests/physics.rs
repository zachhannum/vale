//! The column physics on the GPU against the CPU physics of `isotherm-sim`.
//! The columns are a tropical convecting column, a subtropical dry column, a
//! polar night column, a stratus deck, and random perturbations of them. Each
//! part is run on the GPU from the state that the CPU has before the part, so
//! the differences of the parts do not add up.
//!
//! Run them with `DISPLAY=:99 cargo test --release -p isotherm-gpu --test physics -- --ignored`.

#![allow(clippy::needless_range_loop, clippy::type_complexity)]

use std::sync::OnceLock;

use isotherm_gpu::Gpu;
use isotherm_gpu::physics::{GpuPhysics, field, out};
use isotherm_sim::atmos::boundary::{self, BoundaryIn, tofd_a1_from_sd};
use isotherm_sim::atmos::clouds::{self, CloudIn};
use isotherm_sim::atmos::{
    BANDS, CP, Cache, ColumnIn, ColumnOut, ColumnState, Physics, Scratch, TILES, Tile,
    condensation, convection, geopotential, radiation, step_column,
};
use isotherm_sim::dycore::vertical::Levels;
use isotherm_sim::model::saturation;

const L: usize = 16;
const DT: f64 = 1800.0;

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
        eprintln!("adapter: {} ({:?})", gpu.info.name, gpu.info.backend);
        gpu
    })
}

fn levels() -> Levels {
    Levels::sigma(Levels::plan_eta(L), 1.0e5)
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
    fn normal(&mut self) -> f64 {
        (self.range(0.0, 1.0) + self.range(0.0, 1.0) + self.range(0.0, 1.0) - 1.5) * 2.0
    }
}

/// One column of the test, as the CPU keeps it. The wind is two components in
/// the basis `e1`, `e2` of the cell; the GPU has the vector of 3 components.
#[derive(Clone)]
struct Col {
    ps: f64,
    t: Vec<f64>,
    q: Vec<f64>,
    u: Vec<f64>,
    v: Vec<f64>,
    tiles: [Tile; TILES],
    phi_s: f64,
    oro_a1: f64,
    ins: [f64; BANDS],
    dry_tau: f64,
    e1: [f64; 3],
    e2: [f64; 3],
}

impl Col {
    fn wind(&self, k: usize) -> [f64; 3] {
        std::array::from_fn(|c| self.u[k] * self.e1[c] + self.v[k] * self.e2[c])
    }
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|x| x / n)
}

fn basis(rng: &mut Rng) -> ([f64; 3], [f64; 3]) {
    let a = unit([rng.normal(), rng.normal(), rng.normal()]);
    let b = [rng.normal(), rng.normal(), rng.normal()];
    let d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let e2 = unit([b[0] - d * a[0], b[1] - d * a[1], b[2] - d * a[2]]);
    (a, e2)
}

/// The kind of a column: 0 tropical convecting, 1 subtropical dry over land
/// and sea, 2 polar night with sea ice, 3 stratus over cold water.
fn column(kind: usize, perturb: bool, rng: &mut Rng, vert: &Levels) -> Col {
    let (ts, ex, rh0, rh1) = match kind {
        0 => (300.0, 0.19, 0.25, 0.7),
        1 => (295.0, 0.20, 0.05, 0.1),
        2 => (240.0, 0.12, 0.5, 0.2),
        4 => (302.0, 0.19, 0.5, 0.85),
        5 => (291.0, 0.19, 0.3, 0.3),
        6 => (232.0, 0.12, 0.4, 0.4),
        _ => (289.0, 0.19, 0.5, 0.45),
    };
    let jitter = |rng: &mut Rng, s: f64| if perturb { rng.normal() * s } else { 0.0 };
    let ps = 1.0e5 + jitter(rng, 1200.0);
    let ts = ts + jitter(rng, 1.5);
    let mut t = Vec::new();
    let mut q = Vec::new();
    for k in 0..L {
        let p = 0.5 * (vert.half(k, ps) + vert.half(k + 1, ps));
        let sigma = p / ps;
        let mut tk = (ts * sigma.powf(ex)).max(205.0);
        match kind {
            0 => {
                if k == L - 1 {
                    tk += 1.6;
                }
            }
            1 => {
                if (0.75..0.9).contains(&sigma) {
                    tk += 4.0;
                }
            }
            2 => {
                tk += 14.0 * (1.0 - sigma) * (sigma > 0.6) as u8 as f64;
            }
            _ => {
                if sigma < 0.84 && sigma > 0.5 {
                    tk += 6.0;
                }
            }
        }
        tk += jitter(rng, 0.4);
        let (qs, _) = saturation(tk, p);
        let mut rh = rh0 + (rh1 - rh0) * sigma * sigma;
        if kind == 3 && sigma > 0.8 {
            rh = 0.97;
        }
        // 4: moist, with a deep run of adjacent cloudy layers. 5: two cloud
        // groups apart, with clear air between. 6: ice cloud of a cold column.
        match kind {
            4 if (0.3..0.92).contains(&sigma) => rh = 0.98,
            5 if (0.78..0.9).contains(&sigma) || (0.36..0.48).contains(&sigma) => rh = 0.99,
            6 if (0.4..0.85).contains(&sigma) => rh = 0.99,
            _ => {}
        }
        if kind == 0 && k == L - 1 {
            rh = 0.97;
        }
        let rh = (rh * (1.0 + jitter(rng, 0.1))).clamp(0.01, 1.05);
        t.push(tk);
        q.push(if sigma < 0.1 { 3e-6 } else { rh * qs });
    }
    let mut tile = |share: f64, t_s: f64, wet: f64, z0: f64, alb: f64, cap: f64, cond: f64| Tile {
        share,
        t_s: t_s + jitter(rng, 1.0),
        wetness: wet,
        z0,
        albedo: [alb, alb + 0.05],
        capacity: cap,
        conductance: cond,
        t_deep: if cond > 0.0 { 271.0 } else { t_s },
    };
    let (tiles, ins, phi_s) = match kind {
        0 | 4 => (
            [
                tile(0.0, 300.0, 0.5, 0.05, 0.2, 2e6, 0.0),
                tile(1.0, 302.0, 1.0, 2e-4, 0.07, 4e6, 0.0),
                tile(0.0, 270.0, 1.0, 1e-3, 0.6, 0.0, 2.0),
            ],
            [330.0, 220.0],
            0.0,
        ),
        1 => (
            [
                tile(0.6, 306.0, 0.2, 0.05, 0.28, 2e6, 0.0),
                tile(0.4, 296.0, 1.0, 2e-4, 0.07, 4e6, 0.0),
                tile(0.0, 270.0, 1.0, 1e-3, 0.6, 0.0, 2.0),
            ],
            [380.0, 260.0],
            if perturb { rng.range(0.0, 2.5e4) } else { 0.0 },
        ),
        2 | 6 => (
            [
                tile(0.0, 240.0, 0.8, 0.05, 0.8, 2e6, 0.0),
                tile(0.2, 271.3, 1.0, 2e-4, 0.07, 4e6, 0.0),
                tile(0.8, 238.0, 1.0, 1e-3, 0.6, 0.0, 2.0),
            ],
            if kind == 6 { [120.0, 80.0] } else { [0.0, 0.0] },
            0.0,
        ),
        _ => (
            [
                tile(0.0, 290.0, 0.5, 0.05, 0.2, 2e6, 0.0),
                tile(1.0, 288.0, 1.0, 2e-4, 0.07, 4e6, 0.0),
                tile(0.0, 270.0, 1.0, 1e-3, 0.6, 0.0, 2.0),
            ],
            [210.0, 140.0],
            0.0,
        ),
    };
    let (e1, e2) = basis(rng);
    let speed = if perturb { rng.range(0.5, 14.0) } else { 6.0 };
    let (u, v): (Vec<f64>, Vec<f64>) = (0..L)
        .map(|k| {
            let s = speed * (0.4 + 0.6 * k as f64 / L as f64);
            let a = if perturb {
                rng.range(0.0, std::f64::consts::TAU)
            } else {
                0.7
            };
            (s * a.cos(), s * a.sin())
        })
        .unzip();
    let oro_a1 = if kind == 1 && perturb {
        tofd_a1_from_sd(rng.range(10.0, 120.0))
    } else {
        0.0
    };
    Col {
        ps,
        t,
        q,
        u,
        v,
        tiles,
        phi_s,
        oro_a1,
        ins: [
            ins[0] * (1.0 + jitter(rng, 0.05)),
            ins[1] * (1.0 + jitter(rng, 0.05)),
        ],
        dry_tau: 1.0 + jitter(rng, 0.1),
        e1,
        e2,
    }
}

fn columns(per_kind: usize) -> Vec<Col> {
    columns_of(per_kind, 4)
}

/// The columns of the first `kinds` kinds, 7 with the moist, the cloudy, and
/// the cold columns of the radiation tests.
fn columns_of(per_kind: usize, kinds: usize) -> Vec<Col> {
    let vert = levels();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut v = Vec::new();
    for kind in 0..kinds {
        for i in 0..per_kind {
            v.push(column(kind, i > 0, &mut rng, &vert));
        }
    }
    v
}

fn halves(vert: &Levels, ps: f64) -> (Vec<f64>, Vec<f64>) {
    let h: Vec<f64> = (0..=L).map(|k| vert.half(k, ps)).collect();
    let f = (0..L).map(|k| 0.5 * (h[k] + h[k + 1])).collect();
    (h, f)
}

/// The state of a column after each part of the CPU physics.
#[derive(Clone)]
struct State {
    t: Vec<f64>,
    q: Vec<f64>,
    u: Vec<f64>,
    v: Vec<f64>,
}

struct Parts {
    cache: Cache,
    conv: (State, f64, Option<usize>, usize),
    cond: (State, f64),
    dry: State,
    bound: (State, boundary::BoundaryOut, [Tile; TILES]),
}

/// The parts of `step_column` one after the other, for a column with a new
/// cache and the radiation computed.
fn cpu_parts(phys: &Physics, vert: &Levels, c: &Col) -> Parts {
    cpu_parts_mu(phys, vert, c, radiation::MU0_EFFECTIVE)
}

/// As `cpu_parts`, with the cosine of the zenith angle `mu0` of the shortwave.
fn cpu_parts_mu(phys: &Physics, vert: &Levels, c: &Col, mu0: f64) -> Parts {
    let (p_half, p_full) = halves(vert, c.ps);
    let mut sc = Scratch::new(L);
    let mut cache = Cache::new(L);
    let mut tiles = c.tiles;
    let mut s = State {
        t: c.t.clone(),
        q: c.q.clone(),
        u: c.u.clone(),
        v: c.v.clone(),
    };
    geopotential(c.phi_s, &p_half, &s.t, &mut sc.phi, &mut sc.phi_half);
    clouds::layer_clouds(
        phys,
        &CloudIn {
            p_full: &p_full,
            t: &s.t,
            q: &s.q,
            p_s: c.ps,
            conv_rain: cache.conv_rain,
            conv_base: cache.conv_base,
            conv_top: cache.conv_top,
            water_share: tiles[1].share,
        },
        &mut cache.cloud,
    );
    if !phys.clouds {
        cache.cloud.iter_mut().for_each(|x| *x = 0.0);
    }
    cache.cover = clouds::total_cover(&cache.cloud);
    radiation::optical_depth(
        phys,
        c.dry_tau,
        &p_half,
        &s.q,
        &s.t,
        &mut sc.tau,
        &mut sc.tau_w,
    );
    let t4: f64 = tiles.iter().map(|tl| tl.share * tl.t_s.powi(4)).sum();
    let lw = radiation::longwave(
        phys,
        &p_half,
        &sc.tau,
        &sc.tau_w,
        &cache.cloud,
        &s.q,
        &s.t,
        t4,
        &mut sc.up,
        &mut sc.down,
        &mut sc.lw_work,
        &mut cache.lw_heating,
    );
    let sw = radiation::shortwave(
        phys,
        &p_half,
        &s.q,
        &s.t,
        &cache.cloud,
        cache.cover,
        c.ins,
        mu0,
        &mut cache.sw_heating,
    );
    cache.olr = lw.olr;
    cache.lw_down = lw.down_surface;
    cache.lw_up = lw.up_surface;
    cache.sw_air = sw.air;
    cache.sw_down = sw.down_surface;
    cache.reflectance = sw.reflectance;
    cache.valid = true;
    for k in 0..L {
        s.t[k] += (cache.lw_heating[k] + cache.sw_heating[k]) * DT;
    }
    let conv = convection::sbm(phys, &p_half, &p_full, &mut s.t, &mut s.q, DT, &mut sc);
    let after_conv = s.clone();
    let conv_top = if conv.rain > 0.0 { conv.top } else { None };
    let rain = condensation::condense(phys, &p_half, &p_full, &mut s.t, &mut s.q);
    let after_cond = s.clone();
    if phys.gray_profile.is_none() {
        convection::dry_adjust(&p_half, &p_full, &mut s.t, &mut s.q, &mut s.u, &mut s.v);
    }
    let after_dry = s.clone();
    let mut sw_absorbed = [0.0; TILES];
    for b in 0..BANDS {
        let r = cache.reflectance[b];
        for (i, tile) in tiles.iter().enumerate() {
            let a = tile.albedo[b];
            let d = cache.sw_down[b];
            sw_absorbed[i] += d * (1.0 - a) / (1.0 - a * r);
        }
    }
    let bo = boundary::solve(
        phys,
        &BoundaryIn {
            p_half: &p_half,
            p_full: &p_full,
            phi_s: c.phi_s,
            lw_down: cache.lw_down,
            sw_absorbed,
            oro_a1: c.oro_a1,
            dt: DT,
        },
        &mut s.t,
        &mut s.q,
        &mut s.u,
        &mut s.v,
        &mut tiles,
        &mut sc,
    );
    Parts {
        cache,
        conv: (after_conv, conv.rain, conv_top, conv.base),
        cond: (after_cond, rain),
        dry: after_dry,
        bound: (s, bo, tiles),
    }
}

/// The GPU physics with the columns loaded.
fn load(phys: &Physics, cols: &[Col]) -> GpuPhysics {
    let vert = levels();
    let g = GpuPhysics::new(gpu(), cols.len(), &vert, phys).expect("the physics builds");
    let ps: Vec<f64> = cols.iter().map(|c| c.ps).collect();
    let t: Vec<f64> = cols.iter().flat_map(|c| c.t.clone()).collect();
    let q: Vec<f64> = cols.iter().flat_map(|c| c.q.clone()).collect();
    let w: Vec<[f64; 3]> = cols
        .iter()
        .flat_map(|c| (0..L).map(|k| c.wind(k)))
        .collect();
    g.set_columns(&ps, &t, &q, &w);
    let phi: Vec<f64> = cols.iter().map(|c| c.phi_s).collect();
    let a1: Vec<f64> = cols.iter().map(|c| c.oro_a1).collect();
    let tau: Vec<f64> = cols.iter().map(|c| c.dry_tau).collect();
    let ins: Vec<[f64; 2]> = cols.iter().map(|c| c.ins).collect();
    g.set_inputs(&phi, &a1, &tau, &ins);
    let tiles: Vec<[Tile; 3]> = cols.iter().map(|c| c.tiles).collect();
    g.set_tiles(&tiles);
    g.set_cache(&vec![Cache::new(L); cols.len()]);
    g
}

fn wind_of(cols: &[Col], s: &[&State]) -> Vec<[f64; 3]> {
    let mut v = Vec::new();
    for (c, s) in cols.iter().zip(s) {
        for k in 0..L {
            v.push(std::array::from_fn(|x| s.u[k] * c.e1[x] + s.v[k] * c.e2[x]));
        }
    }
    v
}

fn flat(s: &[&State], f: impl Fn(&State) -> &Vec<f64>) -> Vec<f64> {
    s.iter().flat_map(|x| f(x).clone()).collect()
}

/// The difference of a GPU array from the CPU array.
struct Diff {
    max: f64,
    rms: f64,
    cpu_rms: f64,
    exceed: usize,
    worst: usize,
    count: usize,
}

/// Compares the arrays. An entry exceeds when its difference is more than
/// `rel` of the RMS of the CPU values plus `abs`.
fn compare(name: &str, gpu: &[f64], cpu: &[f64], rel: f64, abs: f64) -> Diff {
    assert_eq!(gpu.len(), cpu.len(), "{name}");
    let n = cpu.len();
    let cpu_rms = (cpu.iter().map(|x| x * x).sum::<f64>() / n as f64).sqrt();
    let tol = rel * cpu_rms + abs;
    let (mut max, mut sum, mut exceed, mut worst) = (0.0f64, 0.0, 0, 0);
    for i in 0..n {
        let d = (gpu[i] - cpu[i]).abs();
        if !d.is_finite() {
            exceed += 1;
            worst = i;
            max = f64::INFINITY;
            continue;
        }
        if d > max {
            max = d;
            worst = i;
        }
        sum += d * d;
        if d > tol {
            exceed += 1;
        }
    }
    let rms = (sum / n as f64).sqrt();
    eprintln!(
        "{name:28} max {max:9.3e} rms {rms:9.3e} cpu-rms {cpu_rms:9.3e} tol {tol:9.3e} exceed {exceed}/{n} worst@{worst}"
    );
    Diff {
        max,
        rms,
        cpu_rms,
        exceed,
        worst,
        count: n,
    }
}

/// At most 0.1 % of the entries exceed, and one entry at least (a column at the threshold of the dry adjustment flips).
fn few(d: &Diff, what: &str) {
    let allowed = (d.count / 1000).max(1);
    assert!(
        d.exceed <= allowed,
        "{what}: {} of {} entries exceed (worst at {}), max {:e} rms {:e} of {:e}",
        d.exceed,
        d.count,
        d.worst,
        d.max,
        d.rms,
        d.cpu_rms
    );
}

fn f64s(v: &[f32]) -> Vec<f64> {
    v.iter().map(|&x| f64::from(x)).collect()
}

/// A field of the scratch of each column, `L` levels.
fn scratch(g: &GpuPhysics, fld: usize) -> Vec<f64> {
    let raw = g.read_scratch(fld);
    let mut v = Vec::new();
    for i in 0..g.columns() {
        for k in 0..L {
            v.push(f64::from(raw[i * (L + 1) + k]));
        }
    }
    v
}

fn gpu_state(g: &GpuPhysics, cols: &[Col]) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let t = scratch(g, field::T);
    let q = scratch(g, field::Q);
    let w: Vec<Vec<f64>> = (0..3).map(|c| scratch(g, field::W + c)).collect();
    let _ = cols;
    (t, q, w.concat())
}

/// The wind of the CPU state in 3 components, `[comp][i * L + k]`.
fn cpu_wind3(cols: &[Col], s: &[&State]) -> Vec<f64> {
    let w = wind_of(cols, s);
    (0..3).flat_map(|c| w.iter().map(move |v| v[c])).collect()
}

fn earth() -> Physics {
    Physics::earth()
}

fn aqua() -> Physics {
    let mut p = Physics::earth();
    p.gray_profile = Some(0.1);
    p.clouds = false;
    p
}

fn cache_scalars(g: &GpuPhysics) -> Vec<f32> {
    g.read_cache()
}

/// The GPU is in f32 and the CPU in f64, with the same order of operations. The
/// largest differences are 5e-5 of the RMS of the heating (the flux
/// differences of layers of thin optical depth lose digits), 3e-6 of the RMS
/// for the fluxes, and 1e-5 for the clouds. An entry exceeds at 2e-4 of the
/// RMS for the longwave heating, 1e-4 for the shortwave heating and the
/// reflectance, 1e-5 for the longwave fluxes, and 5e-5 for the shortwave
/// fluxes: the reflection of a thick cloud changes with its fraction about
/// as much as the flux, so the shortwave fluxes carry the error of the
/// clouds.
fn check_radiation(phys: &Physics, cols: &[Col], mu0: f64) {
    eprintln!("mu0 {mu0}");
    let vert = levels();
    let parts: Vec<Parts> = cols
        .iter()
        .map(|c| cpu_parts_mu(phys, &vert, c, mu0))
        .collect();
    let g = load(phys, cols);
    g.set_mu0(mu0);
    g.set_step(DT, true);
    g.run(&["phys_prep", "phys_rad"]);
    let raw = cache_scalars(&g);
    let width = 3 * (L + 1) + 16;
    let get = |f: &dyn Fn(&Cache) -> Vec<f64>, at: &dyn Fn(usize) -> usize| {
        let mut gp = Vec::new();
        let mut cp = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            let c = f(&p.cache);
            for (j, x) in c.iter().enumerate() {
                cp.push(*x);
                gp.push(f64::from(raw[i * width + at(j)]));
            }
        }
        (gp, cp)
    };
    let s0 = 3 * (L + 1);
    let cases: [(
        &str,
        Box<dyn Fn(&Cache) -> Vec<f64>>,
        Box<dyn Fn(usize) -> usize>,
        f64,
        f64,
    ); 11] = [
        (
            "cloud",
            Box::new(|c| c.cloud.clone()),
            Box::new(|j| 2 * (L + 1) + j),
            1e-4,
            2e-5,
        ),
        (
            "cover",
            Box::new(|c| vec![c.cover]),
            Box::new(move |_| s0 + 1),
            1e-4,
            2e-5,
        ),
        (
            "lw heating",
            Box::new(|c| c.lw_heating.clone()),
            Box::new(|j| j),
            2e-4,
            0.0,
        ),
        (
            "sw heating",
            Box::new(|c| c.sw_heating.clone()),
            Box::new(|j| L + 1 + j),
            1e-4,
            0.0,
        ),
        (
            "olr",
            Box::new(|c| vec![c.olr]),
            Box::new(move |_| s0 + 2),
            1e-5,
            0.0,
        ),
        (
            "lw down",
            Box::new(|c| vec![c.lw_down]),
            Box::new(move |_| s0 + 3),
            1e-5,
            0.0,
        ),
        (
            "lw up",
            Box::new(|c| vec![c.lw_up]),
            Box::new(move |_| s0 + 4),
            1e-5,
            0.0,
        ),
        (
            "sw air",
            Box::new(|c| vec![c.sw_air]),
            Box::new(move |_| s0 + 5),
            5e-5,
            0.0,
        ),
        (
            "sw down",
            Box::new(|c| c.sw_down.to_vec()),
            Box::new(move |j| s0 + 6 + j),
            5e-5,
            0.0,
        ),
        (
            "reflectance",
            Box::new(|c| c.reflectance.to_vec()),
            Box::new(move |j| s0 + 8 + j),
            1e-4,
            0.0,
        ),
        (
            "valid",
            Box::new(|c| vec![f64::from(c.valid)]),
            Box::new(move |_| s0),
            1e-6,
            0.0,
        ),
    ];
    for (name, f, at, rel, abs) in cases {
        let (gp, cp) = get(&*f, &*at);
        let d = compare(name, &gp, &cp, rel, abs);
        few(&d, name);
    }
}

#[test]
#[ignore = "gpu"]
fn the_radiation_matches_the_cpu() {
    // The sun low, at the mean of the lit half, and high.
    for mu0 in [0.1, radiation::MU0_EFFECTIVE, 0.95] {
        check_radiation(&earth(), &columns_of(40, 7), mu0);
    }
}

#[test]
#[ignore = "gpu"]
fn the_gray_radiation_matches_the_cpu() {
    let mut cols = columns(32);
    for c in &mut cols {
        c.dry_tau = 6.0;
    }
    check_radiation(&aqua(), &cols, radiation::MU0_EFFECTIVE);
}

#[test]
#[ignore = "gpu"]
fn the_gray_radiation_with_clouds_matches_the_cpu() {
    let mut cols = columns_of(24, 7);
    for c in &mut cols {
        c.dry_tau = 6.0;
    }
    let mut phys = aqua();
    phys.clouds = true;
    check_radiation(&phys, &cols, radiation::MU0_EFFECTIVE);
}

/// Runs each part on the GPU from the CPU state before the part, and
/// compares the state after it.
fn check_parts(phys: &Physics, cols: &[Col]) {
    let vert = levels();
    let parts: Vec<Parts> = cols.iter().map(|c| cpu_parts(phys, &vert, c)).collect();
    let g = load(phys, cols);
    g.set_step(DT, true);
    g.run(&["phys_prep"]);
    let start: Vec<State> = cols
        .iter()
        .map(|c| State {
            t: c.t.clone(),
            q: c.q.clone(),
            u: c.u.clone(),
            v: c.v.clone(),
        })
        .collect();
    // The convection, from the CPU cache.
    let caches: Vec<Cache> = parts.iter().map(|p| p.cache.clone()).collect();
    g.set_cache(&caches);
    g.run(&["phys_conv"]);
    let after: Vec<&State> = parts.iter().map(|p| &p.conv.0).collect();
    let (t, q, _) = gpu_state(&g, cols);
    let rel = |x: &[f64]| x.to_vec();
    let d = compare("convection T", &t, &flat(&after, |s| &s.t), 0.0, 5e-4);
    few(&d, "convection T");
    let d = compare("convection q", &q, &flat(&after, |s| &s.q), 1e-5, 1e-8);
    few(&d, "convection q");
    let o = f64s(&g.read_out());
    let rain: Vec<f64> = (0..cols.len())
        .map(|i| o[i * out::STRIDE + out::PRECIP_CONV])
        .collect();
    let cpu_rain: Vec<f64> = parts.iter().map(|p| p.conv.1 / DT).collect();
    let d = compare("convective rain", &rain, &cpu_rain, 1e-3, 1e-9);
    few(&d, "convective rain");
    let tops: Vec<f64> = (0..cols.len())
        .map(|i| o[i * out::STRIDE + out::CONV_TOP])
        .collect();
    let cpu_tops: Vec<f64> = parts
        .iter()
        .map(|p| {
            if p.conv.1 > 0.0 || p.conv.2.is_some() {
                p.conv.2.map_or(-1.0, |t| t as f64)
            } else {
                -1.0
            }
        })
        .collect();
    let flips = tops
        .iter()
        .zip(&cpu_tops)
        .filter(|(a, b)| {
            // The GPU output has the top also for shallow convection.
            **a != **b && !(**b < 0.0 && **a >= 0.0)
        })
        .count();
    eprintln!(
        "convection top differs in {flips} of {} columns",
        cols.len()
    );
    assert!(flips <= cols.len() / 200);
    let _ = (start, rel);
    // The condensation, from the CPU state after the convection.
    let w = wind_of(cols, &after);
    g.write_scratch_state(&flat(&after, |s| &s.t), &flat(&after, |s| &s.q), &w);
    g.run(&["phys_condense"]);
    let after2: Vec<&State> = parts.iter().map(|p| &p.cond.0).collect();
    let (t, q, _) = gpu_state(&g, cols);
    let d = compare("condensation T", &t, &flat(&after2, |s| &s.t), 0.0, 5e-4);
    few(&d, "condensation T");
    let d = compare("condensation q", &q, &flat(&after2, |s| &s.q), 1e-5, 1e-8);
    few(&d, "condensation q");
    let o = f64s(&g.read_out());
    let rain: Vec<f64> = (0..cols.len())
        .map(|i| o[i * out::STRIDE + out::PRECIP_LS])
        .collect();
    let cpu_rain: Vec<f64> = parts.iter().map(|p| p.cond.1 / DT).collect();
    let d = compare("large-scale rain", &rain, &cpu_rain, 1e-3, 1e-9);
    few(&d, "large-scale rain");
    // The dry adjustment, from the CPU state after the condensation.
    let w = wind_of(cols, &after2);
    g.write_scratch_state(&flat(&after2, |s| &s.t), &flat(&after2, |s| &s.q), &w);
    g.run(&["phys_dry"]);
    let after3: Vec<&State> = parts.iter().map(|p| &p.dry).collect();
    let (t, q, w) = gpu_state(&g, cols);
    let d = compare("dry adjustment T", &t, &flat(&after3, |s| &s.t), 0.0, 5e-4);
    few(&d, "dry adjustment T");
    let d = compare("dry adjustment q", &q, &flat(&after3, |s| &s.q), 1e-5, 1e-8);
    few(&d, "dry adjustment q");
    let d = compare(
        "dry adjustment wind",
        &w,
        &cpu_wind3(cols, &after3),
        1e-6,
        1e-5,
    );
    few(&d, "dry adjustment wind");
    // The boundary layer, from the CPU state after the dry adjustment.
    let w = wind_of(cols, &after3);
    g.write_scratch_state(&flat(&after3, |s| &s.t), &flat(&after3, |s| &s.q), &w);
    g.set_cache(&caches);
    g.run(&["phys_bound"]);
    let after4: Vec<&State> = parts.iter().map(|p| &p.bound.0).collect();
    let (t, q, w) = gpu_state(&g, cols);
    let d = compare("boundary T", &t, &flat(&after4, |s| &s.t), 0.0, 5e-4);
    few(&d, "boundary T");
    let d = compare("boundary q", &q, &flat(&after4, |s| &s.q), 1e-5, 1e-8);
    few(&d, "boundary q");
    let d = compare("boundary wind", &w, &cpu_wind3(cols, &after4), 1e-5, 1e-4);
    few(&d, "boundary wind");
    let ts = g.read_tile_temperatures();
    let cpu_ts: Vec<f64> = parts
        .iter()
        .flat_map(|p| p.bound.2.iter().map(|t| t.t_s))
        .collect();
    let d = compare("tile temperature", &ts, &cpu_ts, 0.0, 5e-4);
    few(&d, "tile temperature");
    let o = f64s(&g.read_out());
    let fluxes: [(&str, usize, Box<dyn Fn(&boundary::TileFlux) -> f64>, f64); 5] = [
        ("sensible", 0, Box::new(|f| f.sensible), 1e-4),
        ("latent", 1, Box::new(|f| f.latent), 1e-4),
        ("evaporation", 2, Box::new(|f| f.evaporation), 1e-4),
        ("lw net", 3, Box::new(|f| f.lw_net), 1e-4),
        ("conduction", 4, Box::new(|f| f.conduction), 1e-4),
    ];
    for (name, at, f, rel) in fluxes {
        let mut gp = Vec::new();
        let mut cp = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            for t in 0..TILES {
                if p.bound.2[t].share > 0.0 {
                    gp.push(o[i * out::STRIDE + out::TILE + t * out::TILE_STRIDE + at]);
                    cp.push(f(&p.bound.1.tiles[t]));
                }
            }
        }
        let d = compare(
            &format!("tile {name}"),
            &gp,
            &cp,
            rel,
            1e-2 * (name != "evaporation") as u8 as f64 + 1e-9,
        );
        few(&d, name);
    }
    let ke: Vec<f64> = (0..cols.len())
        .map(|i| o[i * out::STRIDE + out::KE_HEATING])
        .collect();
    let cpu_ke: Vec<f64> = parts.iter().map(|p| p.bound.1.ke_heating).collect();
    let d = compare("ke heating", &ke, &cpu_ke, 1e-3, 1e-6);
    few(&d, "ke heating");
    let height: Vec<f64> = (0..cols.len())
        .map(|i| o[i * out::STRIDE + out::HEIGHT])
        .collect();
    let cpu_h: Vec<f64> = parts.iter().map(|p| p.bound.1.height).collect();
    let d = compare("boundary layer height", &height, &cpu_h, 1e-4, 0.0);
    few(&d, "height");
    let _ = (CP, ColumnOut::default());
}

#[test]
#[ignore = "gpu"]
fn the_parts_match_the_cpu() {
    check_parts(&earth(), &columns(64));
}

#[test]
#[ignore = "gpu"]
fn the_parts_of_the_aquaplanet_match_the_cpu() {
    let mut cols = columns(32);
    for c in &mut cols {
        c.dry_tau = 6.0;
    }
    check_parts(&aqua(), &cols);
}

/// The CPU step of a column from a cache, and its tendencies.
fn cpu_step(
    phys: &Physics,
    vert: &Levels,
    c: &Col,
    cache: &mut Cache,
    refresh: bool,
) -> (State, ColumnOut, [Tile; TILES]) {
    let (p_half, p_full) = halves(vert, c.ps);
    let x = ColumnIn {
        phys,
        p_half: &p_half,
        p_full: &p_full,
        phi_s: c.phi_s,
        oro_a1: c.oro_a1,
        insolation: c.ins,
        dry_tau: c.dry_tau,
        dt: DT,
        update_radiation: refresh,
    };
    let mut tiles = c.tiles;
    let mut s = State {
        t: c.t.clone(),
        q: c.q.clone(),
        u: c.u.clone(),
        v: c.v.clone(),
    };
    let mut st = ColumnState {
        t: &mut s.t,
        q: &mut s.q,
        u: &mut s.u,
        v: &mut s.v,
        tiles: &mut tiles,
    };
    let mut o = ColumnOut::default();
    step_column(&x, &mut st, cache, &mut Scratch::new(L), &mut o);
    (s, o, tiles)
}

fn check_step(phys: &Physics, cols: &[Col]) {
    let vert = levels();
    let g = load(phys, cols);
    // The first step: a new cache, so the radiation is computed.
    let mut caches = vec![Cache::new(L); cols.len()];
    let mut results: Vec<(State, ColumnOut, [Tile; TILES])> = cols
        .iter()
        .zip(&mut caches)
        .map(|(c, ca)| cpu_step(phys, &vert, c, ca, true))
        .collect();
    g.step(DT, true);
    compare_step(&g, cols, &results, 1);
    // The second step, held radiation, from the state of the CPU.
    let next: Vec<Col> = cols
        .iter()
        .zip(&results)
        .map(|(c, (s, _, tiles))| Col {
            t: s.t.clone(),
            q: s.q.clone(),
            u: s.u.clone(),
            v: s.v.clone(),
            tiles: *tiles,
            ..c.clone()
        })
        .collect();
    let ps: Vec<f64> = next.iter().map(|c| c.ps).collect();
    let t: Vec<f64> = next.iter().flat_map(|c| c.t.clone()).collect();
    let q: Vec<f64> = next.iter().flat_map(|c| c.q.clone()).collect();
    let w: Vec<[f64; 3]> = next
        .iter()
        .flat_map(|c| (0..L).map(|k| c.wind(k)))
        .collect();
    g.set_columns(&ps, &t, &q, &w);
    let tiles: Vec<[Tile; 3]> = next.iter().map(|c| c.tiles).collect();
    g.set_tiles(&tiles);
    g.set_cache(&caches);
    results = next
        .iter()
        .zip(&mut caches)
        .map(|(c, ca)| cpu_step(phys, &vert, c, ca, false))
        .collect();
    g.step(DT, false);
    compare_step(&g, &next, &results, 2);
}

fn compare_step(
    g: &GpuPhysics,
    cols: &[Col],
    results: &[(State, ColumnOut, [Tile; TILES])],
    n: usize,
) {
    let (gt, gq, gw) = g.read_tendencies();
    let tag = |s: &str| format!("step {n} {s}");
    let mut cpu_t = Vec::new();
    let mut cpu_q = Vec::new();
    let mut cpu_w = Vec::new();
    let mut gpu_w = Vec::new();
    for (i, (c, (s, _, _))) in cols.iter().zip(results).enumerate() {
        for k in 0..L {
            cpu_t.push((s.t[k] - c.t[k]) / DT);
            cpu_q.push((s.q[k] - c.q[k]) / DT);
            let w0 = c.wind(k);
            let w1: [f64; 3] = std::array::from_fn(|x| s.u[k] * c.e1[x] + s.v[k] * c.e2[x]);
            for x in 0..3 {
                cpu_w.push((w1[x] - w0[x]) / DT);
                gpu_w.push(f64::from(gw[4 * (i * L + k) + x]));
            }
        }
    }
    // The rounding of the state (T 3e-5 K) over the step is 2e-8 K/s.
    let d = compare(&tag("T tendency"), &f64s(&gt), &cpu_t, 2e-4, 1e-7);
    few(&d, "T tendency");
    let d = compare(&tag("q tendency"), &f64s(&gq), &cpu_q, 1e-4, 1e-11);
    few(&d, "q tendency");
    let d = compare(&tag("wind tendency"), &gpu_w, &cpu_w, 1e-4, 5e-8);
    few(&d, "wind tendency");
    let o = f64s(&g.read_out());
    let scalars: [(&str, usize, Box<dyn Fn(&ColumnOut) -> f64>, f64, f64); 11] = [
        (
            "convective rain",
            out::PRECIP_CONV,
            Box::new(|o| o.precip_convective),
            1e-3,
            1e-9,
        ),
        (
            "large-scale rain",
            out::PRECIP_LS,
            Box::new(|o| o.precip_large_scale),
            1e-3,
            1e-9,
        ),
        ("olr", out::OLR, Box::new(|o| o.olr), 1e-4, 0.0),
        ("lw down", out::LW_DOWN, Box::new(|o| o.lw_down), 1e-4, 0.0),
        ("sw air", out::SW_AIR, Box::new(|o| o.sw_air), 1e-4, 0.0),
        (
            "sw reflected",
            out::SW_REFLECTED,
            Box::new(|o| o.sw_reflected),
            1e-4,
            1e-4,
        ),
        (
            "cloud cover",
            out::COVER,
            Box::new(|o| o.cloud_cover),
            1e-4,
            2e-5,
        ),
        (
            "lapse",
            out::LAPSE,
            Box::new(|o| o.lapse_k_per_km),
            1e-4,
            1e-3,
        ),
        ("t_a", out::T_A, Box::new(|o| o.t_a), 0.0, 5e-4),
        (
            "lw mismatch",
            out::LW_MISMATCH,
            Box::new(|o| o.lw_mismatch),
            1e-4,
            5e-3,
        ),
        (
            "lw mismatch since",
            out::LW_MISMATCH_SINCE,
            Box::new(|o| o.lw_mismatch_since_update),
            1e-5,
            2.0,
        ),
    ];
    for (name, at, f, rel, abs) in scalars {
        let gp: Vec<f64> = (0..cols.len()).map(|i| o[i * out::STRIDE + at]).collect();
        let cp: Vec<f64> = results.iter().map(|r| f(&r.1)).collect();
        let d = compare(&tag(name), &gp, &cp, rel, abs);
        few(&d, name);
    }
    for (name, at, f) in [
        (
            "sensible",
            0usize,
            Box::new(|f: &boundary::TileFlux| f.sensible)
                as Box<dyn Fn(&boundary::TileFlux) -> f64>,
        ),
        ("latent", 1, Box::new(|f| f.latent)),
        ("lw net", 3, Box::new(|f| f.lw_net)),
        ("exchange", 8, Box::new(|f| f.exchange)),
        ("delta T", 9, Box::new(|f| f.delta_t)),
    ] {
        let mut gp = Vec::new();
        let mut cp = Vec::new();
        for (i, r) in results.iter().enumerate() {
            for t in 0..TILES {
                if r.2[t].share > 0.0 {
                    gp.push(o[i * out::STRIDE + out::TILE + t * out::TILE_STRIDE + at]);
                    cp.push(f(&r.1.boundary.tiles[t]));
                }
            }
        }
        let d = compare(
            &tag(&format!("tile {name}")),
            &gp,
            &cp,
            1e-4,
            if name == "delta T" { 5e-4 } else { 1e-2 },
        );
        few(&d, name);
    }
}

#[test]
#[ignore = "gpu"]
fn the_column_physics_matches_the_cpu() {
    check_step(&earth(), &columns(64));
}

#[test]
#[ignore = "gpu"]
fn the_aquaplanet_column_physics_matches_the_cpu() {
    let mut cols = columns(32);
    for c in &mut cols {
        c.dry_tau = 6.0;
    }
    check_step(&aqua(), &cols);
}

/// The energy and the water of the columns before and after a step on the
/// GPU, in f64 from the f32 state.
#[test]
#[ignore = "gpu"]
fn the_budgets_of_the_column_close() {
    let phys = earth();
    let vert = levels();
    let cols = columns(64);
    let g = load(&phys, &cols);
    g.step(DT, true);
    let o = f64s(&g.read_out());
    let (gt, gq, gw) = g.read_tendencies();
    let (mut worst_e, mut worst_w, mut worst_e_cpu, mut worst_w_cpu) =
        (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let (mut sum_e, mut sum_w) = (0.0, 0.0);
    for (i, c) in cols.iter().enumerate() {
        let (p_half, _) = halves(&vert, c.ps);
        let (mut de, mut dw) = (0.0, 0.0);
        for k in 0..L {
            let m = (p_half[k + 1] - p_half[k]) / phys.g;
            let dt_k = f64::from(gt[i * L + k]) * DT;
            let dq_k = f64::from(gq[i * L + k]) * DT;
            // The kinetic energy that the friction removes is heat.
            let w0 = c.wind(k);
            let w1: [f64; 3] =
                std::array::from_fn(|x| w0[x] + f64::from(gw[4 * (i * L + k) + x]) * DT);
            let ke = |w: [f64; 3]| 0.5 * (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]);
            de += m * (CP * dt_k + phys.lv * dq_k + ke(w1) - ke(w0));
            dw += m * dq_k;
        }
        let ob = |j: usize| o[i * out::STRIDE + j];
        let (mut flux, mut evap) = (0.0, 0.0);
        for t in 0..TILES {
            let share = c.tiles[t].share;
            let at = out::TILE + t * out::TILE_STRIDE;
            flux += share * (ob(at) + ob(at + 1) - ob(at + 3));
            evap += share * ob(at + 2);
        }
        let expected_e = DT * (ob(out::SW_AIR) - ob(out::OLR) + flux - ob(out::LW_MISMATCH));
        let precip = ob(out::PRECIP_CONV) + ob(out::PRECIP_LS);
        let expected_w = DT * (evap - precip);
        // The CPU residual of the same column, in f64.
        let mut cache = Cache::new(L);
        let (s, co, _) = cpu_step(&phys, &vert, c, &mut cache, true);
        let (mut cde, mut cdw) = (0.0, 0.0);
        for k in 0..L {
            let m = (p_half[k + 1] - p_half[k]) / phys.g;
            let ke = |u: f64, v: f64| 0.5 * (u * u + v * v);
            cde += m
                * (CP * (s.t[k] - c.t[k]) + phys.lv * (s.q[k] - c.q[k]) + ke(s.u[k], s.v[k])
                    - ke(c.u[k], c.v[k]));
            cdw += m * (s.q[k] - c.q[k]);
        }
        let b = &co.boundary;
        let cflux: f64 = (0..TILES)
            .map(|t| {
                c.tiles[t].share * (b.tiles[t].sensible + b.tiles[t].latent - b.tiles[t].lw_net)
            })
            .sum();
        let cevap: f64 = (0..TILES)
            .map(|t| c.tiles[t].share * b.tiles[t].evaporation)
            .sum();
        let cexp_e = DT * (co.sw_air - co.olr + cflux - co.lw_mismatch);
        let cexp_w = DT * (cevap - co.precip_convective - co.precip_large_scale);
        let r_e = (de - expected_e) / DT;
        let r_w = (dw - expected_w) / DT;
        let cr_e = (cde - cexp_e) / DT;
        let cr_w = (cdw - cexp_w) / DT;
        worst_e = worst_e.max(r_e.abs());
        worst_w = worst_w.max(r_w.abs());
        worst_e_cpu = worst_e_cpu.max(cr_e.abs());
        worst_w_cpu = worst_w_cpu.max(cr_w.abs());
        sum_e += r_e * r_e;
        sum_w += r_w * r_w;
    }
    let n = cols.len() as f64;
    eprintln!(
        "energy residual W/m2: gpu worst {worst_e:.3e} rms {:.3e}; cpu worst {worst_e_cpu:.3e}",
        (sum_e / n).sqrt()
    );
    eprintln!(
        "water residual kg/m2/s: gpu worst {worst_w:.3e} rms {:.3e}; cpu worst {worst_w_cpu:.3e}",
        (sum_w / n).sqrt()
    );
    // The CPU closes to the rounding of f64; the GPU to that of f32 in the
    // moist static energy of a column, 3e9 J/m2 in 1800 s.
    assert!(worst_e_cpu < 1e-6, "the CPU budget");
    assert!(worst_e < 0.5, "the energy of a column closes to 0.5 W/m2");
    assert!(worst_w < 1e-8, "the water of a column closes");
}

/// The time of the physics of one core step, in microseconds, at cs16 and
/// cs32 (6 N^2 columns). It is not a test of a result.
#[test]
#[ignore = "gpu"]
fn manual_physics_timing() {
    let phys = earth();
    let cols16 = columns(64);
    for n in [16usize, 32] {
        let count = 6 * n * n;
        let cols: Vec<Col> = (0..count)
            .map(|i| cols16[i % cols16.len()].clone())
            .collect();
        let g = load(&phys, &cols);
        for refresh in [true, false] {
            g.set_step(DT, refresh);
            g.run(&isotherm_gpu::physics::STAGES);
            g.wait();
            let reps = 20;
            let t = std::time::Instant::now();
            for _ in 0..reps {
                g.run(&isotherm_gpu::physics::STAGES);
            }
            g.wait();
            let us = t.elapsed().as_secs_f64() * 1e6 / reps as f64;
            eprintln!("cs{n} ({count} columns), radiation {refresh}: {us:.0} us per call");
        }
        for stage in isotherm_gpu::physics::STAGES {
            g.set_step(DT, true);
            let t = std::time::Instant::now();
            for _ in 0..20 {
                g.run(&[stage]);
            }
            g.wait();
            eprintln!(
                "  {stage}: {:.0} us",
                t.elapsed().as_secs_f64() * 1e6 / 20.0
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The link to the core.

fn jw_core(n: usize) -> isotherm_sim::dycore::step::Core {
    use isotherm_sim::dycore::Mesh;
    use isotherm_sim::dycore::cases::lat_lon;
    use isotherm_sim::dycore::forcing::{jw_initial, jw_orography};
    use isotherm_sim::dycore::step::{Core, Params};
    let grid = isotherm_sim::Grid::new(n);
    let params = Params {
        a: 6.371229e6,
        t_ref: 320.0,
        threads: 4,
        tracer_every: 4,
        ..Params::earth()
    };
    let phis = jw_orography(&Mesh::new(&grid));
    let mut c = Core::new(&grid, levels(), params, phis);
    jw_initial(&mut c, true);
    let (nc, l) = (c.mesh.cells, c.levels());
    for k in 0..l {
        let sigma = (k as f64 + 0.5) / l as f64;
        for i in 0..nc {
            let (lat, lon) = lat_lon(c.mesh.cell_center[i]);
            c.s.q[k * nc + i] = 0.012 * sigma * sigma * (1.2 + (2.0 * lon).sin() * lat.cos());
        }
    }
    c
}

/// The state of a core goes to the columns, the wind tendency goes to the
/// edges as on the CPU, and the core adds the tendencies in its step.
#[test]
#[ignore = "gpu"]
fn the_columns_and_the_core_exchange_the_state_and_the_tendencies() {
    use isotherm_gpu::GpuCore;
    use isotherm_gpu::physics::Couple;
    use std::sync::Arc;
    let cpu = jw_core(16);
    let (n, ne) = (cpu.mesh.cells, cpu.mesh.edges);
    let make = |hook: bool| {
        let mut core = GpuCore::new(
            gpu(),
            &cpu.grid,
            &cpu.mesh,
            &cpu.vert,
            &cpu.params,
            &cpu.phis,
        )
        .expect("the core builds");
        core.upload(&cpu.s, &cpu.hist);
        let phys = GpuPhysics::new(gpu(), n, &cpu.vert, &earth()).expect("the physics builds");
        let couple = Arc::new(Couple::new(&phys, &core).expect("the link builds"));
        if hook {
            core.set_physics(Some(couple.clone()));
        }
        (core, phys, couple)
    };
    let (mut core, phys, couple) = make(true);
    let phi: Vec<f64> = cpu.phis.clone();
    phys.set_inputs(&phi, &vec![0.0; n], &vec![1.0; n], &vec![[300.0, 200.0]; n]);
    let tile = |share: f64| Tile {
        share,
        t_s: 296.0,
        wetness: 1.0,
        z0: 2e-4,
        albedo: [0.07, 0.07],
        capacity: 4e6,
        conductance: 0.0,
        t_deep: 296.0,
    };
    phys.set_tiles(&vec![[tile(0.0), tile(1.0), tile(0.0)]; n]);
    phys.set_cache(&vec![Cache::new(L); n]);
    let dt = 1200.0;
    phys.step_block(&couple, dt, true);
    let l = L;
    // The gathered state.
    let ps = f64s(&gpu().read_f32(phys.buffer("ps"), n));
    let tt = f64s(&gpu().read_f32(phys.buffer("tt"), n * l));
    let qq = f64s(&gpu().read_f32(phys.buffer("qq"), n * l));
    let ww = f64s(&gpu().read_f32(phys.buffer("ww"), 4 * n * l));
    let (mut cpu_t, mut cpu_q, mut cpu_w, mut gpu_w) = (vec![], vec![], vec![], vec![]);
    for i in 0..n {
        for k in 0..l {
            cpu_t.push(cpu.s.t[k * n + i]);
            cpu_q.push(cpu.s.q[k * n + i]);
            let edges = &cpu.mesh.cell_edges[i];
            let r = &cpu.mesh.rec_cov[i];
            let f = edges.map(|e| cpu.s.u[k * ne + e as usize]);
            for c in 0..3 {
                cpu_w.push(r[0][c] * f[0] + r[1][c] * f[1] + r[2][c] * f[2] + r[3][c] * f[3]);
                gpu_w.push(ww[4 * (i * l + k) + c]);
            }
        }
    }
    let d = compare("gathered ps", &ps, &cpu.s.ps, 1e-7, 0.0);
    few(&d, "ps");
    let d = compare("gathered T", &tt, &cpu_t, 1e-6, 0.0);
    few(&d, "T");
    let d = compare("gathered q", &qq, &cpu_q, 1e-6, 0.0);
    few(&d, "q");
    let d = compare("gathered wind", &gpu_w, &cpu_w, 1e-6, 0.0);
    few(&d, "wind");
    // The scatter of the wind tendency of the cells to the edges.
    let tw = f64s(&gpu().read_f32(phys.buffer("tend_w"), 4 * n * l));
    let tu = f64s(&couple.read_edge_tendency());
    let (mut cpu_u, mut gpu_u) = (vec![], vec![]);
    for e in 0..ne {
        let [c1, c2] = cpu.mesh.edge_cells[e];
        let t = &cpu.mesh.edge_t[e];
        for k in 0..l {
            let at = |c: u32| (c as usize * l + k) * 4;
            let mut d = 0.0;
            for x in 0..3 {
                d += 0.5 * (tw[at(c1) + x] + tw[at(c2) + x]) * t[x];
            }
            cpu_u.push(d);
            gpu_u.push(tu[e * l + k]);
        }
    }
    let d = compare("scattered wind tendency", &gpu_u, &cpu_u, 1e-5, 1e-12);
    few(&d, "scatter");
    assert!(d.cpu_rms > 1e-9, "the tendency is not zero");
    // The core adds the tendencies in a step. A core with no link is the
    // reference.
    let (mut plain, _, _) = make(false);
    let t_tend = f64s(&gpu().read_f32(phys.buffer("tend_t"), n * l));
    let q_tend = f64s(&gpu().read_f32(phys.buffer("tend_q"), n * l));
    let step = 600.0;
    core.step(1, step);
    plain.step(1, step);
    let diff = |name: &str| -> Vec<f64> {
        let (a, b) = (core.read_field(name), plain.read_field(name));
        a.iter().zip(&b).map(|(a, b)| f64::from(a - b)).collect()
    };
    let scaled = |v: &[f64]| v.iter().map(|x| x * step).collect::<Vec<f64>>();
    let d = compare("added T", &diff("t"), &scaled(&t_tend), 1e-3, 3e-5);
    few(&d, "added T");
    let d = compare("added q", &diff("q"), &scaled(&q_tend), 1e-3, 1e-9);
    few(&d, "added q");
    let d = compare("added u", &diff("u"), &scaled(&gpu_u), 1e-3, 1e-5);
    few(&d, "added u");
}
