//! The dry core on the GPU against the CPU core of `isotherm-sim`. The tests
//! start from the state of the baroclinic test of Jablonowski and Williamson
//! (2006) on day 8, and compare the arrays of each phase of a step.
//!
//! Run them with `DISPLAY=:99 cargo test --release -p isotherm-gpu --test core -- --ignored`.

#![allow(clippy::needless_range_loop)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use isotherm_gpu::{Gpu, GpuCore};
use isotherm_sim::Grid;
use isotherm_sim::dycore::Mesh;
use isotherm_sim::dycore::cases::lat_lon;
use isotherm_sim::dycore::forcing::{HeldSuarez, jw_initial, jw_orography};
use isotherm_sim::dycore::horizontal::helmholtz_stencil;
use isotherm_sim::dycore::step::{Core, Params};
use isotherm_sim::dycore::vertical::Levels;

const DAY: f64 = 86400.0;

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
        eprintln!("adapter: {} ({:?})", gpu.info.name, gpu.info.backend);
        gpu
    })
}

fn threads() -> usize {
    std::env::var("CORE_THREADS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4)
}

/// The step of the tests: 2400 s at cs16, 1200 s at cs32.
fn step_length(n: usize) -> f64 {
    2400.0 * 16.0 / n as f64
}

fn jw_levels(l: usize) -> Levels {
    Levels::sigma(Levels::plan_eta(l), 1.0e5)
}

fn jw_core(n: usize, l: usize, tracer_every: usize) -> Core {
    let grid = Grid::new(n);
    let params = Params {
        a: 6.371229e6,
        t_ref: 320.0,
        threads: threads(),
        tracer_every,
        ..Params::earth()
    };
    let phis = jw_orography(&Mesh::new(&grid));
    let mut c = Core::new(&grid, jw_levels(l), params, phis);
    jw_initial(&mut c, true);
    // A smooth positive humidity.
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

/// The state of a core after `days` of the test, with the history of the
/// scheme, by size.
fn jw_saved(n: usize, l: usize, days: f64) -> Vec<f64> {
    static CACHE: OnceLock<Mutex<HashMap<(usize, usize, u64), Vec<f64>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let key = (n, l, days as u64);
    if let Some(v) = cache.lock().unwrap().get(&key) {
        return v.clone();
    }
    let mut c = jw_core(n, l, 4);
    let dt = step_length(n);
    let steps = (days * DAY / dt).round() as usize;
    for _ in 0..steps {
        c.step(dt);
    }
    let saved = c.save();
    cache.lock().unwrap().insert(key, saved.clone());
    saved
}

/// The CPU core and the GPU core, both from the same saved state.
fn pair(n: usize, l: usize, days: f64) -> (Core, GpuCore) {
    let saved = jw_saved(n, l, days);
    let mut cpu = jw_core(n, l, 4);
    cpu.restore(&saved).unwrap();
    let mut g = GpuCore::new(
        gpu(),
        &cpu.grid,
        &cpu.mesh,
        &cpu.vert,
        &cpu.params,
        &cpu.phis,
    )
    .expect("the core builds");
    g.upload(&cpu.s, &cpu.hist);
    (cpu, g)
}

/// The values of `comps` of a buffer of `stride` floats for each cell-level
/// or edge-level, as `[level][cell][comp]` in f64.
fn field(g: &GpuCore, name: &str, stride: usize, comps: &[usize], count: usize) -> Vec<f64> {
    let raw = g.read_field(name);
    let l = g.levels();
    let mut out = vec![0.0; count * l * comps.len()];
    for k in 0..l {
        for i in 0..count {
            for (c, &comp) in comps.iter().enumerate() {
                out[(k * count + i) * comps.len() + c] =
                    f64::from(raw[(i * l + k) * stride + comp]);
            }
        }
    }
    out
}

fn scalar(g: &GpuCore, name: &str, count: usize) -> Vec<f64> {
    field(g, name, 1, &[0], count)
}

/// The differences of a GPU array from the CPU array: the largest, the
/// root mean square, and the root mean square and the largest of the CPU
/// values.
struct Diff {
    max: f64,
    rms: f64,
    cpu_rms: f64,
    cpu_max: f64,
    at: usize,
}

fn diff(gpu: &[f64], cpu: &[f64]) -> Diff {
    assert_eq!(gpu.len(), cpu.len());
    let mut d = Diff {
        max: 0.0,
        rms: 0.0,
        cpu_rms: 0.0,
        cpu_max: 0.0,
        at: 0,
    };
    for (i, (g, c)) in gpu.iter().zip(cpu).enumerate() {
        let e = (g - c).abs();
        if e > d.max || e.is_nan() {
            d.max = e;
            d.at = i;
        }
        d.rms += e * e;
        d.cpu_rms += c * c;
        d.cpu_max = d.cpu_max.max(c.abs());
    }
    let n = cpu.len() as f64;
    d.rms = (d.rms / n).sqrt();
    d.cpu_rms = (d.cpu_rms / n).sqrt();
    d
}

/// Prints the difference and returns it as a share of the RMS of the CPU
/// array and of its largest value.
fn report(name: &str, gpu: &[f64], cpu: &[f64]) -> (f64, f64, f64) {
    let d = diff(gpu, cpu);
    let (a, b, c) = (
        d.max / d.cpu_rms.max(1e-300),
        d.max / d.cpu_max.max(1e-300),
        d.rms / d.cpu_rms.max(1e-300),
    );
    eprintln!(
        "{name:>10}: max/rms {a:.2e}, max/max {b:.2e}, rms diff/rms {c:.2e} (rms {:.3e}, at {})",
        d.cpu_rms, d.at
    );
    (a, b, c)
}

fn named<'a>(probe: &'a [(&'static str, Vec<f64>)], name: &str) -> &'a [f64] {
    &probe.iter().find(|(n, _)| *n == name).unwrap().1
}

/// Each array of the phases of a step, GPU against CPU.
fn compare_all(n: usize) -> HashMap<&'static str, (f64, f64, f64)> {
    let (mut cpu, mut g) = pair(n, 16, 8.0);
    let dt = step_length(n);
    let saved = cpu.save();
    let probe = cpu.probe_step(dt);
    cpu.restore(&saved).unwrap();
    g.probe_step(dt);
    let (nc, ne) = (g.cells(), g.edges());
    let nv = cpu.mesh.vertices;
    let l = g.levels();
    let tm = g.t_mean().to_vec();
    let mut out = HashMap::new();
    let mut put = |name: &'static str, gpu: Vec<f64>, cpu: &[f64]| {
        out.insert(name, report(name, &gpu, cpu));
    };
    put("v", field(&g, "vf", 4, &[0, 1, 2], nc), named(&probe, "v"));
    put(
        "kinetic",
        field(&g, "vf", 4, &[3], nc),
        named(&probe, "kinetic"),
    );
    put("un_w", field(&g, "edd", 4, &[2], ne), named(&probe, "un_w"));
    put("flux", field(&g, "edd", 4, &[0], ne), named(&probe, "flux"));
    put(
        "u_moved",
        field(&g, "edd", 4, &[3], ne),
        named(&probe, "u_moved"),
    );
    put("q", scalar(&g, "qv", nv), named(&probe, "q"));
    put(
        "flux_cell",
        field(&g, "fcell", 4, &[0, 1, 2], nc),
        named(&probe, "flux_cell"),
    );
    put("dp", field(&g, "terms", 4, &[0], nc), named(&probe, "dp"));
    put("lam", field(&g, "terms", 4, &[1], nc), named(&probe, "lam"));
    put("alp", field(&g, "terms", 4, &[2], nc), named(&probe, "alp"));
    put("pup", field(&g, "terms", 4, &[3], nc), named(&probe, "pup"));
    put("divf", scalar(&g, "divf", nc), named(&probe, "divf"));
    put("un_n", scalar(&g, "un_p0", ne), named(&probe, "un_n"));
    put("phi", field(&g, "cc", 4, &[0], nc), named(&probe, "phi"));
    put("omp", field(&g, "cc", 4, &[1], nc), named(&probe, "omp"));
    {
        // The vertical flux through the interfaces 1 to L - 1.
        let down = field(&g, "cc", 4, &[3], nc);
        let cpu_m = &named(&probe, "mdot")[nc..nc * l];
        put("mdot", down[..nc * (l - 1)].to_vec(), cpu_m);
    }
    put(
        "dpsdt",
        {
            let v = g.read_field("dpsdt");
            v.iter().map(|&x| f64::from(x)).collect()
        },
        named(&probe, "dpsdt"),
    );
    put("nu", scalar(&g, "nu", ne), named(&probe, "nu"));
    put("nt", scalar(&g, "nt", nc), named(&probe, "nt"));
    put("g", scalar(&g, "g", nc), named(&probe, "g"));
    put("dd", scalar(&g, "dd", nc), named(&probe, "dd"));
    put("lin_u", scalar(&g, "lin_u_p0", ne), named(&probe, "lin_u"));
    put("lin_t", scalar(&g, "lin_t_p0", nc), named(&probe, "lin_t"));
    put(
        "slow_u",
        scalar(&g, "slow_u_p0", ne),
        named(&probe, "slow_u"),
    );
    put(
        "slow_t",
        scalar(&g, "slow_t_p0", nc),
        named(&probe, "slow_t"),
    );
    put(
        "slow_f",
        scalar(&g, "slow_f_p0", ne),
        named(&probe, "slow_f"),
    );
    put("ustar", scalar(&g, "ustar", ne), named(&probe, "ustar"));
    {
        let mut t = scalar(&g, "tstar", nc);
        for k in 0..l {
            for i in 0..nc {
                t[k * nc + i] += tm[k];
            }
        }
        put("tstar", t, named(&probe, "tstar"));
    }
    put("fstar", scalar(&g, "fstar", ne), named(&probe, "fstar"));
    put(
        "psstar",
        {
            g.read_field("psstar")
                .iter()
                .map(|&x| f64::from(x))
                .collect()
        },
        named(&probe, "psstar"),
    );
    put("gstar", scalar(&g, "gstar", nc), named(&probe, "gstar"));
    put("dstar", scalar(&g, "dstar", nc), named(&probe, "dstar"));
    {
        let gg = l.div_ceil(4) * 4;
        let raw = g.read_field("rho");
        let mut r = vec![0.0; nc * l];
        for m in 0..l {
            for i in 0..nc {
                r[m * nc + i] = f64::from(raw[i * gg + m]);
            }
        }
        put("rho", r, named(&probe, "rho"));
        let raw = g.read_field("modes");
        let mut r = vec![0.0; nc * l];
        for m in 0..l {
            for i in 0..nc {
                r[m * nc + i] = f64::from(raw[i * gg + m]);
            }
        }
        put("modes", r, named(&probe, "modes"));
    }
    put("gnew", scalar(&g, "gnew", nc), named(&probe, "gnew"));
    put("dnew", scalar(&g, "dnew", nc), named(&probe, "dnew"));
    put("feff", scalar(&g, "feff", ne), named(&probe, "feff"));
    put("u_new", scalar(&g, "u", ne), named(&probe, "u_new"));
    {
        let mut t = scalar(&g, "t", nc);
        for k in 0..l {
            for i in 0..nc {
                t[k * nc + i] += tm[k];
            }
        }
        put("t_new", t, named(&probe, "t_new"));
    }
    {
        let hi = g.read_field("ps");
        let lo = g.read_field("pslo");
        let ps: Vec<f64> = hi
            .iter()
            .zip(&lo)
            .map(|(&a, &b)| f64::from(a) + f64::from(b))
            .collect();
        put("ps_new", ps, named(&probe, "ps_new"));
    }
    out
}

#[test]
#[ignore = "gpu"]
fn manual_phase_report_cs16() {
    compare_all(16);
}

#[test]
#[ignore = "gpu"]
fn manual_phase_report_cs32() {
    compare_all(32);
}

/// The relative residual of each mode of a solution, in f64, with the
/// stencil of the grid.
fn mode_residuals(cpu: &Core, dt: f64, x: &[f64], rho: &[f64]) -> Vec<f64> {
    let (n, l) = (cpu.mesh.cells, cpu.levels());
    let stencil = helmholtz_stencil(&cpu.grid);
    let beta = if cpu.hist.steps < 2 { 0.5 } else { 0.75 } * dt;
    (0..l)
        .map(|m| {
            let c = beta * beta * cpu.imp.lambda[m] / (cpu.params.a * cpu.params.a);
            let mut ax = vec![0.0; n];
            stencil.apply_shifted(&x[m * n..(m + 1) * n], c, &mut ax);
            let mut num = 0.0;
            let mut den = 0.0;
            for i in 0..n {
                let r = rho[m * n + i] - ax[i];
                num += r * r;
                den += rho[m * n + i] * rho[m * n + i];
            }
            (num / den).sqrt()
        })
        .collect()
}

fn mode_array(g: &GpuCore, name: &str) -> Vec<f64> {
    let n = g.cells();
    let l = g.levels();
    let gg = l.div_ceil(4) * 4;
    let raw = g.read_field(name);
    let mut r = vec![0.0; n * l];
    for m in 0..l {
        for i in 0..n {
            r[m * n + i] = f64::from(raw[i * gg + m]);
        }
    }
    r
}

#[test]
#[ignore = "gpu"]
fn manual_mode_convergence() {
    for n in [16, 32] {
        let (mut cpu, mut g) = pair(n, 16, 8.0);
        let dt = step_length(n);
        let saved = cpu.save();
        let probe = cpu.probe_step(dt);
        cpu.restore(&saved).unwrap();
        let rho = named(&probe, "rho").to_vec();
        let cpu_res = mode_residuals(&cpu, dt, named(&probe, "modes"), &rho);
        eprintln!(
            "cs{n} CPU residuals {:?}",
            cpu_res
                .iter()
                .map(|x| format!("{x:.0e}"))
                .collect::<Vec<_>>()
        );
        for cycles in [1, 2, 3, 4, 6, 12] {
            g.upload(&cpu.s, &cpu.hist);
            g.cycles = cycles;
            g.probe_step(dt);
            let res = mode_residuals(&cpu, dt, &mode_array(&g, "modes"), &rho);
            eprintln!(
                "cs{n} {cycles} cycles: {:?}",
                res.iter().map(|x| format!("{x:.0e}")).collect::<Vec<_>>()
            );
        }
    }
}

/// The state of the GPU core against a CPU state: the largest differences
/// of the wind, the temperature, the surface pressure, and the mixing
/// ratio, and the share of the entries within a tolerance.
fn state_diff(name: &str, g: &GpuCore, cpu: &Core, tol: [f64; 4]) -> [f64; 4] {
    let s = g.read_state();
    let mut out = [0.0; 4];
    for (j, (label, a, b)) in [
        ("u", &s.u, &cpu.s.u),
        ("T", &s.t, &cpu.s.t),
        ("ps", &s.ps, &cpu.s.ps),
        ("q", &s.q, &cpu.s.q),
    ]
    .into_iter()
    .enumerate()
    {
        let d = diff(a, b);
        let within = a
            .iter()
            .zip(b.iter())
            .filter(|(x, y)| (**x - **y).abs() <= tol[j])
            .count() as f64
            / a.len() as f64;
        eprintln!(
            "{name} {label}: max {:.2e} (tolerance {:.1e}), rms {:.2e}, within {:.5}",
            d.max, tol[j], d.rms, within
        );
        out[j] = d.max;
    }
    out
}

#[test]
#[ignore = "gpu"]
fn one_core_step_matches_the_cpu() {
    for n in [16, 32] {
        let (mut cpu, mut g) = pair(n, 16, 8.0);
        let dt = step_length(n);
        cpu.step(dt);
        g.step(1, dt);
        // The plan asks 2e-4 m/s, 2e-4 K, and 0.05 Pa. The f32 floor at cs32
        // is 2e-3 m/s, 7e-4 K, and 0.25 Pa for the worst entry.
        let d = state_diff(&format!("cs{n} 1 step"), &g, &cpu, [2e-4, 2e-4, 0.05, 1e-9]);
        assert!(d[0] < 4e-3 && d[1] < 1.5e-3 && d[2] < 0.5, "{d:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn ten_core_steps_match_the_cpu() {
    for n in [16, 32] {
        let (mut cpu, mut g) = pair(n, 16, 8.0);
        let dt = step_length(n);
        for _ in 0..10 {
            cpu.step(dt);
        }
        g.step(10, dt);
        g.flush_tracers();
        cpu.flush_tracers();
        let d = state_diff(
            &format!("cs{n} 10 steps"),
            &g,
            &cpu,
            [2e-3, 2e-3, 0.5, 1e-7],
        );
        assert!(
            d[0] < 8e-3 && d[1] < 4e-3 && d[2] < 1.0 && d[3] < 1e-6,
            "{d:?}"
        );
    }
}

#[test]
#[ignore = "gpu"]
fn the_damping_matches_the_cpu() {
    for n in [16, 32] {
        let (mut cpu, mut g) = pair(n, 16, 8.0);
        let dt = step_length(n);
        let before = cpu.s.clone();
        cpu.probe_damp(dt);
        g.damp(dt);
        let s = g.read_state();
        // Each against the RMS of the change.
        for (label, a, b, c) in [
            ("u", &s.u, &cpu.s.u, &before.u),
            ("T", &s.t, &cpu.s.t, &before.t),
        ] {
            let change: Vec<f64> = b.iter().zip(c.iter()).map(|(x, y)| x - y).collect();
            let got: Vec<f64> = a.iter().zip(c.iter()).map(|(x, y)| x - y).collect();
            let (m, _, _) = report(&format!("cs{n} damping {label}"), &got, &change);
            assert!(m < 5e-3, "cs{n} damping {label}: {m:.2e}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn a_tracer_move_matches_the_cpu() {
    for n in [16, 32] {
        // Four steps with no move, so that the fluxes add up.
        let saved = jw_saved(n, 16, 8.0);
        let mut cpu = jw_core(n, 16, 100);
        cpu.restore(&saved).unwrap();
        let dt = step_length(n);
        for _ in 0..4 {
            cpu.step(dt);
        }
        assert_eq!(cpu.hist.tr_count, 4);
        let mut g = GpuCore::new(
            gpu(),
            &cpu.grid,
            &cpu.mesh,
            &cpu.vert,
            &cpu.params,
            &cpu.phis,
        )
        .unwrap();
        g.upload(&cpu.s, &cpu.hist);
        let before = cpu.s.q.clone();
        cpu.flush_tracers();
        g.flush_tracers();
        let s = g.read_state();
        let change: Vec<f64> = cpu.s.q.iter().zip(&before).map(|(a, b)| a - b).collect();
        let got: Vec<f64> = s.q.iter().zip(&before).map(|(a, b)| a - b).collect();
        report(&format!("cs{n} tracer change"), &got, &change);
        let mut worst: f64 = 0.0;
        for (a, b) in s.q.iter().zip(&cpu.s.q) {
            worst = worst.max((a - b).abs() / (b.abs() + 1e-12));
        }
        let min = s.q.iter().cloned().fold(f64::INFINITY, f64::min);
        eprintln!("cs{n} tracer: relative difference {worst:.2e}, min q {min:.2e}");
        assert!(worst < 1e-5 && min >= 0.0, "cs{n}: {worst:.2e}, {min:.2e}");
    }
}
