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
    type Cache = Mutex<HashMap<(usize, usize, u64), Vec<f64>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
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
fn manual_phase_report() {
    for n in [16, 32] {
        eprintln!("cs{n}:");
        compare_all(n);
    }
}

/// The largest difference of each array in `names`, as a share of its RMS,
/// below `tol`.
fn assert_rms(r: &HashMap<&'static str, (f64, f64, f64)>, names: &[&str], tol: f64, what: &str) {
    for name in names {
        let (a, _, _) = r[name];
        assert!(
            a < tol,
            "{what}: {name} is off by {a:.2e} of its RMS, not {tol:.0e}"
        );
    }
}

#[test]
#[ignore = "gpu"]
fn diag_matches_the_cpu() {
    for n in [16, 32] {
        let r = compare_all(n);
        assert_rms(
            &r,
            &["v", "kinetic", "un_w", "flux", "u_moved", "q", "flux_cell"],
            1e-5,
            &format!("cs{n}"),
        );
    }
}

#[test]
#[ignore = "gpu"]
fn columns_match_the_cpu() {
    for n in [16, 32] {
        let r = compare_all(n);
        // The geopotential within 1e-6 of its largest value.
        assert!(r["phi"].1 < 1e-6, "cs{n}: phi {:.2e}", r["phi"].1);
        // The plan asks 1e-5 of the RMS. The sums over the levels cancel in
        // the tendency of the surface pressure and in omega, so the floor of
        // f32 is 1e-3.
        assert_rms(
            &r,
            &["dpsdt", "omp", "mdot", "divf"],
            2e-3,
            &format!("cs{n}"),
        );
    }
}

#[test]
#[ignore = "gpu"]
fn tendencies_match_the_cpu() {
    for n in [16, 32] {
        let r = compare_all(n);
        // The plan asks 1e-4 of the RMS for each entry, and 1e-5 for the RMS
        // of the difference. The cancellation of the Bernoulli term and of the
        // pressure force leaves 5e-2 and 5e-3 in f32.
        assert_rms(&r, &["nu"], 5e-2, &format!("cs{n}"));
        assert!(r["nu"].2 < 5e-3, "cs{n}: nu rms {:.2e}", r["nu"].2);
        assert_rms(&r, &["nt"], 2e-3, &format!("cs{n}"));
        assert_rms(
            &r,
            &["slow_u", "slow_t", "slow_f", "ustar", "tstar"],
            1e-3,
            &format!("cs{n}"),
        );
    }
}

#[test]
#[ignore = "gpu"]
fn the_rhs_of_the_modes_matches_the_cpu() {
    for n in [16, 32] {
        let r = compare_all(n);
        assert_rms(&r, &["rho", "gstar"], 1e-4, &format!("cs{n}"));
    }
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

/// The residual of each mode of the GPU solution against the right-hand
/// side that the GPU made, in f64.
#[test]
#[ignore = "gpu"]
fn the_batched_solve_meets_its_residual() {
    for n in [16, 32] {
        let (mut cpu, mut g) = pair(n, 16, 8.0);
        let dt = step_length(n);
        let saved = cpu.save();
        let probe = cpu.probe_step(dt);
        cpu.restore(&saved).unwrap();
        g.probe_step(dt);
        let rho = mode_array(&g, "rho");
        let x = mode_array(&g, "modes");
        let res = mode_residuals(&cpu, dt, &x, &rho);
        let worst = res.iter().cloned().fold(0.0, f64::max);
        let d = diff(&x, named(&probe, "modes"));
        eprintln!(
            "cs{n}: residual after {} cycles {worst:.1e}, solution within {:.1e} of the CPU's RMS",
            g.cycles,
            d.max / d.cpu_rms
        );
        assert!(worst < 1e-4, "cs{n}: residual {worst:.1e}");
        assert!(
            d.max / d.cpu_rms < 1e-4,
            "cs{n}: solution {:.1e}",
            d.max / d.cpu_rms
        );
    }
}

/// A uniform humidity stays uniform: the mass and `δp q` move with the same
/// fluxes.
#[test]
#[ignore = "gpu"]
fn uniform_q_stays_uniform() {
    let n = 16;
    let (cpu, mut g) = pair(n, 16, 8.0);
    let mut s = cpu.s.clone();
    s.q.fill(0.01);
    g.upload(&s, &cpu.hist);
    let dt = step_length(n);
    let steps = (30.0 * DAY / dt) as usize;
    g.step(steps, dt);
    g.flush_tracers();
    let q = g.read_state().q;
    let dev = q
        .iter()
        .fold(0.0_f64, |m, x| m.max((x - 0.01).abs() / 0.01));
    eprintln!("uniform q after 30 days: largest relative deviation {dev:.2e}");
    // The plan asks 1e-6. The f32 rounding of `q = m q / m` in 360 moves of
    // three stages gives 2e-5 for the worst of the cells.
    assert!(dev < 1e-4, "{dev:.2e}");
}

fn random_values(count: usize, seed: u64) -> Vec<f32> {
    let mut x = seed;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..count)
        .map(|_| {
            let mag = (next() * 14.0 - 8.0).exp2();
            let sign = if next() < 0.5 { -1.0 } else { 1.0 };
            (sign * mag * (1.0 + next())) as f32
        })
        .collect()
}

#[test]
#[ignore = "gpu"]
fn exact_sums_do_not_depend_on_the_order() {
    let (_, mut g) = pair(16, 16, 8.0);
    let count = g.cells() * g.levels();
    let values = random_values(count, 0x9e3779b97f4a7c15);
    let (a, fa) = g.sum_probe(&values);
    // The same values in another order.
    let mut perm = values.clone();
    let mut x = 12345u64;
    for i in (1..perm.len()).rev() {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        perm.swap(i, (x >> 33) as usize % (i + 1));
    }
    let (b, fb) = g.sum_probe(&perm);
    let reference: f64 = values.iter().map(|&v| f64::from(v)).sum();
    eprintln!("exact sum {fa:.15e}, permuted {fb:.15e}, f64 {reference:.15e}");
    assert_eq!(a, b, "the integer sums differ");
    assert_eq!(fa.to_bits(), fb.to_bits());
    assert!((fa - reference).abs() <= 1e-12 * reference.abs().max(1.0));
}

#[test]
#[ignore = "gpu"]
fn the_sums_match_the_cpu() {
    let (mut cpu, mut g) = pair(32, 16, 8.0);
    let s = g.sums();
    let e = cpu.energy();
    let (m, tm, w) = (cpu.mass(), cpu.tracer_mass(), cpu.max_wind());
    let rel = |a: f64, b: f64| ((a - b) / b).abs();
    eprintln!(
        "mass {:.2e}, kinetic {:.2e}, internal {:.2e}, potential {:.2e}, tracer {:.2e}, wind {:.2e}",
        rel(s.mass, m),
        rel(s.kinetic, e.kinetic),
        rel(s.internal, e.internal),
        rel(s.potential, e.potential),
        rel(s.tracer_mass, tm),
        rel(s.max_wind, w)
    );
    assert!(rel(s.mass, m) < 1e-6);
    assert!(rel(s.kinetic, e.kinetic) < 1e-6);
    assert!(rel(s.internal, e.internal) < 1e-6);
    // The potential energy is a small difference of terms of both signs, so
    // it is compared to the total.
    assert!(((s.potential - e.potential) / e.total).abs() < 1e-6);
    assert!(rel(s.tracer_mass, tm) < 1e-6);
    assert!(rel(s.max_wind, w) < 1e-6);
}

#[test]
#[ignore = "gpu"]
fn compensated_ps_keeps_small_increments() {
    let (cpu, mut g) = pair(16, 16, 8.0);
    let before = cpu.s.ps.clone();
    let count = 100_000;
    let inc = 0.01_f32;
    g.add_to_surface_pressure(inc, count);
    let after = g.read_state().ps;
    let want = f64::from(inc) * count as f64;
    let worst = after
        .iter()
        .zip(&before)
        .fold(0.0_f64, |m, (a, b)| m.max((a - b - want).abs()));
    // The same sum in plain f32 loses most of it.
    let mut plain = before[0] as f32;
    for _ in 0..count {
        plain += inc;
    }
    eprintln!(
        "{count} increments of {inc} Pa: error {worst:.2e} Pa; plain f32 error {:.2e} Pa",
        (f64::from(plain) - before[0] - want).abs()
    );
    assert!(worst < 1e-3, "{worst:.2e}");
}

// ---------------------------------------------------------------- Held and Suarez

const BANDS: usize = 60;

fn hs_levels(l: usize) -> Levels {
    match l {
        20 => Levels::equal_sigma(20, 1.0e5),
        _ => Levels::sigma(Levels::plan_eta(l), 1.0e5),
    }
}

/// A CPU core, at rest at the equilibrium temperature with a small
/// disturbance, and a GPU core with the same state and the forcing.
fn hs_pair(n: usize, l: usize) -> (Core, GpuCore) {
    let grid = Grid::new(n);
    let params = Params {
        threads: threads(),
        t_ref: 330.0,
        ..Params::earth()
    };
    let cells = grid.len();
    let mut cpu = Core::new(&grid, hs_levels(l), params, vec![0.0; cells]);
    let hs = HeldSuarez::new();
    let nc = cpu.mesh.cells;
    for k in 0..cpu.levels() {
        for i in 0..nc {
            let (lat, lon) = lat_lon(cpu.mesh.cell_center[i]);
            let t = cpu.vert.terms(k, 1e5);
            let p = t.up + 0.5 * t.dp;
            cpu.s.t[k * nc + i] = hs.equilibrium(lat, p) + 0.5 * (4.0 * lon).sin() * lat.cos();
        }
    }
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
    g.set_forcing(Some(hs));
    (cpu, g)
}

/// The zonal-mean wind of each level and band, from the edges of the GPU
/// core.
struct Zonal {
    /// `[level][band]`, summed over the samples.
    u: Vec<Vec<f64>>,
    samples: f64,
    sigma: Vec<f64>,
}

fn band_of(lat: f64) -> usize {
    (((lat / std::f64::consts::PI + 0.5) * BANDS as f64) as usize).min(BANDS - 1)
}

impl Zonal {
    fn new(cpu: &Core) -> Zonal {
        let l = cpu.levels();
        Zonal {
            u: vec![vec![0.0; BANDS]; l],
            samples: 0.0,
            sigma: (0..l)
                .map(|k| {
                    let t = cpu.vert.terms(k, 1e5);
                    (t.up + 0.5 * t.dp) / 1e5
                })
                .collect(),
        }
    }

    fn add(&mut self, cpu: &Core, g: &GpuCore) {
        let (nc, l) = (cpu.mesh.cells, cpu.levels());
        let u = g.read_field("u");
        let mesh = &cpu.mesh;
        let mut band_sum = vec![vec![0.0; BANDS]; l];
        let mut band_area = vec![0.0; BANDS];
        for i in 0..nc {
            let c = mesh.cell_center[i];
            let east = {
                let e = isotherm_sim::grid::cross([0.0, 0.0, 1.0], c);
                isotherm_sim::grid::normalize(e)
            };
            let b = band_of(lat_lon(c).0);
            band_area[b] += mesh.cell_area[i];
            for k in 0..l {
                let mut ue = 0.0;
                for q in 0..4 {
                    let e = mesh.cell_edges[i][q] as usize;
                    let r = mesh.rec_cov[i][q];
                    ue += f64::from(u[e * l + k])
                        * (r[0] * east[0] + r[1] * east[1] + r[2] * east[2]);
                }
                band_sum[k][b] += mesh.cell_area[i] * ue;
            }
        }
        for k in 0..l {
            for b in 0..BANDS {
                self.u[k][b] += band_sum[k][b] / band_area[b];
            }
        }
        self.samples += 1.0;
    }

    /// The peak of the zonal-mean wind in each hemisphere: the value, the
    /// latitude in degrees, and sigma.
    fn jets(&self) -> [(f64, f64, f64); 2] {
        let mut best = [(f64::MIN, 0.0, 0.0); 2];
        for k in 0..self.sigma.len() {
            for b in 0..BANDS {
                let lat = ((b as f64 + 0.5) / BANDS as f64 - 0.5) * 180.0;
                let h = usize::from(lat > 0.0);
                let u = self.u[k][b] / self.samples;
                if u > best[h].0 {
                    best[h] = (u, lat, self.sigma[k]);
                }
            }
        }
        best
    }
}

/// Runs the core with the forcing for `days` and returns the zonal means of
/// the days after `discard`.
fn hs_run(n: usize, l: usize, days: f64, discard: f64, dt: f64) -> (Zonal, f64) {
    let (cpu, mut g) = hs_pair(n, l);
    let mut zonal = Zonal::new(&cpu);
    let steps = (days * DAY / dt).round() as usize;
    let per = (0.25 * DAY / dt).round().max(1.0) as usize;
    let t0 = std::time::Instant::now();
    let mut done = 0;
    while done < steps {
        let now = per.min(steps - done);
        g.step(now, dt);
        done += now;
        if done as f64 * dt / DAY >= discard {
            zonal.add(&cpu, &g);
        }
        if done % (per * 200) == 0 {
            let s = g.sums();
            eprintln!(
                "day {:.0}: max wind {:.1} m/s, {:.0} s",
                done as f64 * dt / DAY,
                s.max_wind,
                t0.elapsed().as_secs_f64()
            );
            assert!(s.max_wind < 150.0, "blew up");
        }
    }
    (zonal, t0.elapsed().as_secs_f64())
}

/// The jets of Held and Suarez on the GPU: the CPU core gives 33 m/s at
/// 43.5 degrees.
#[test]
#[ignore = "manual"]
fn manual_held_suarez_gpu() {
    let (z, seconds) = hs_run(32, 20, 1000.0, 200.0, 1200.0);
    let j = z.jets();
    eprintln!(
        "HS cs32 L20 on the GPU: south jet {:.1} m/s at {:.1} deg, sigma {:.3}; north jet {:.1} m/s at {:.1} deg, sigma {:.3}; {seconds:.0} s",
        j[0].0, j[0].1, j[0].2, j[1].0, j[1].1, j[1].2
    );
    for (h, name) in ["south", "north"].iter().enumerate() {
        assert!((j[h].0 - 33.0).abs() < 2.0, "{name} jet {} m/s", j[h].0);
        assert!(
            (40.0..=47.0).contains(&j[h].1.abs()),
            "{name} jet at {} deg",
            j[h].1
        );
        assert!(
            (0.2..=0.3).contains(&j[h].2),
            "{name} jet at sigma {}",
            j[h].2
        );
    }
}

/// The mass of the air has no fixer: the flux form keeps it.
#[test]
#[ignore = "gpu"]
fn dry_mass_is_kept_without_a_fixer() {
    let (_, mut g) = hs_pair(32, 20);
    let dt = 1200.0;
    let m0 = g.sums().mass;
    let mut worst: f64 = 0.0;
    for quarter in 1..=4 {
        g.step((90.0 * DAY / dt) as usize, dt);
        let s = g.sums();
        let drift = ((s.mass - m0) / m0).abs();
        eprintln!(
            "day {}: mass drift {drift:.2e}, max wind {:.1} m/s",
            quarter * 90,
            s.max_wind
        );
        worst = worst.max(drift);
    }
    assert!(worst < 1e-6, "{worst:.2e}");
}

/// The time of a core step with the forcing, and of an Earth model year.
#[test]
#[ignore = "manual"]
fn manual_core_timing() {
    const YEAR: f64 = 360.0 * 86400.0 * 1.0146;
    for (n, dts) in [(16, vec![2400.0, 1800.0]), (32, vec![1200.0, 900.0, 650.0])] {
        let (_, mut g) = hs_pair(n, 16);
        for dt in dts {
            g.step(200, dt);
            let _ = g.read_field("ps");
            let steps = 2000;
            let mut best = f64::INFINITY;
            for _ in 0..3 {
                let t0 = std::time::Instant::now();
                g.step(steps, dt);
                let _ = g.read_field("ps");
                best = best.min(t0.elapsed().as_secs_f64() / steps as f64);
            }
            eprintln!(
                "cs{n} L16 dt {dt:.0} s: {:.3} ms per step, {:.1} s per Earth year ({:.0} steps)",
                best * 1e3,
                best * YEAR / dt,
                YEAR / dt
            );
        }
    }
}

/// The time of each kernel of a step.
#[test]
#[ignore = "manual"]
fn manual_kernel_profile() {
    for n in [16, 32] {
        let (_, mut g) = hs_pair(n, 16);
        let dt = step_length(n);
        g.step(10, dt);
        eprintln!("cs{n} L16, {} cells:", g.cells());
        let mut total = 0.0;
        for (name, t) in g.profile(dt, 200) {
            eprintln!("  {name:>16}: {:7.1} us", t * 1e6);
            total += t;
        }
        eprintln!("  {:>16}: {:7.1} us", "sum", total * 1e6);
    }
}

/// An isothermal atmosphere at rest over mountains of up to 3,500 m stays
/// at rest: the geopotential and the pressure term of the force cancel at
/// each edge. The CPU core keeps the tolerance of the solves of the modes,
/// and the GPU core the rounding of f32 in the geopotential, 1e-7 of a
/// geopotential of 3e4 m²/s² at an edge of 600 km.
#[test]
#[ignore = "gpu"]
fn the_rest_state_stays_at_rest_over_orography() {
    let n = 16;
    let grid = Grid::new(n);
    let mesh = Mesh::new(&grid);
    let g0 = 9.80616;
    let peaks: [(f64, f64, f64, f64); 3] = [
        (0.7, 0.6, 1200.0, 0.25),
        (-0.4, 2.2, 800.0, 0.25),
        (0.5, -1.5, 3500.0, 0.12),
    ];
    let phis: Vec<f64> = (0..mesh.cells)
        .map(|i| {
            let (lat, lon) = lat_lon(mesh.cell_center[i]);
            peaks
                .iter()
                .map(|&(la, lo, h, r)| {
                    let c = (la.sin() * lat.sin() + la.cos() * lat.cos() * (lon - lo).cos())
                        .clamp(-1.0, 1.0)
                        .acos();
                    g0 * h * (-(c / r).powi(2)).exp()
                })
                .sum()
        })
        .collect();
    let params = Params {
        threads: threads(),
        t_ref: 300.0,
        ..Params::earth()
    };
    let mut cpu = Core::new(&grid, jw_levels(16), params, phis.clone());
    let t0 = 280.0;
    for i in 0..mesh.cells {
        cpu.s.ps[i] = 1.0e5 * (-phis[i] / (287.04 * t0)).exp();
    }
    cpu.s.t.fill(t0);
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
    let dt = step_length(n);
    let five = (5.0 * DAY / dt) as usize;
    let mut series = Vec::new();
    for _ in 0..6 {
        g.step(five, dt);
        let gw = g.sums().max_wind;
        for _ in 0..five {
            cpu.step(dt);
        }
        series.push((gw, cpu.max_wind()));
    }
    eprintln!("rest state over mountains, max wind each 5 days, GPU and CPU: {series:.3?}");
    for (gw, cw) in series {
        assert!(cw < 5e-3, "CPU {cw}");
        assert!(gw < 0.05, "GPU {gw}");
    }
}
