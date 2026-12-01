//! The dry core with the forcing of Held and Suarez (1994), for 600 to 1000
//! days. The tests take an hour or more. Run them with
//! `cargo test --release -p isotherm-sim --test held_suarez_manual -- --ignored`.
//! The zonal means go to `target/proto/core/hs/`.

use std::fmt::Write as _;
use std::time::Instant;

use isotherm_sim::Grid;
use isotherm_sim::dycore::cases::lat_lon;
use isotherm_sim::dycore::forcing::HeldSuarez;
use isotherm_sim::dycore::step::{Core, Params};
use isotherm_sim::dycore::vertical::Levels;
use isotherm_sim::grid::{cross, dot, normalize};

const DAY: f64 = 86400.0;
const BANDS: usize = 60;

pub struct Means {
    /// `[level][band]`.
    pub u: Vec<Vec<f64>>,
    pub t: Vec<Vec<f64>>,
    pub eke: Vec<Vec<f64>>,
    pub ehf: Vec<Vec<f64>>,
    pub sigma: Vec<f64>,
    pub lat: Vec<f64>,
    /// The time mean eddy kinetic energy of each cell, `[level][cell]`.
    pub cell_eke: Vec<Vec<f64>>,
    pub corner_cells: Vec<usize>,
    pub cell_band: Vec<usize>,
    pub seconds: f64,
}

pub fn hs_levels(l: usize) -> Levels {
    match l {
        20 => Levels::equal_sigma(20, 1.0e5),
        // The levels of the plan, as σ levels.
        _ => Levels::sigma(Levels::plan_eta(l), 1.0e5),
    }
}

/// Runs the test and returns the time means of the days after `discard`.
pub fn run(n: usize, levels: Levels, threads: usize, days: f64, discard: f64, dt: f64) -> Means {
    let t0 = Instant::now();
    let grid = Grid::new(n);
    let params = Params {
        threads,
        t_ref: 330.0,
        ..Params::earth()
    };
    let cells = grid.len();
    let mut core = Core::new(&grid, levels, params, vec![0.0; cells]);
    let hs = HeldSuarez::new();
    let (nc, l) = (core.mesh.cells, core.levels());
    // Rest at the equilibrium temperature with a small disturbance.
    for k in 0..l {
        for i in 0..nc {
            let (lat, lon) = lat_lon(core.mesh.cell_center[i]);
            let t = core.vert.terms(k, 1e5);
            let p = t.up + 0.5 * t.dp;
            core.s.t[k * nc + i] = hs.equilibrium(lat, p) + 0.5 * (4.0 * lon).sin() * lat.cos();
        }
    }
    let sigma: Vec<f64> = (0..l)
        .map(|k| {
            let t = core.vert.terms(k, 1e5);
            (t.up + 0.5 * t.dp) / 1e5
        })
        .collect();
    let band_of = |i: usize| {
        let lat = lat_lon(core.mesh.cell_center[i]).0;
        (((lat / std::f64::consts::PI + 0.5) * BANDS as f64) as usize).min(BANDS - 1)
    };
    let cell_band: Vec<usize> = (0..nc).map(band_of).collect();
    let east: Vec<_> = (0..nc)
        .map(|i| normalize(cross([0.0, 0.0, 1.0], core.mesh.cell_center[i])))
        .collect();
    let north: Vec<_> = (0..nc)
        .map(|i| cross(core.mesh.cell_center[i], east[i]))
        .collect();
    let mut acc = Means {
        u: vec![vec![0.0; BANDS]; l],
        t: vec![vec![0.0; BANDS]; l],
        eke: vec![vec![0.0; BANDS]; l],
        ehf: vec![vec![0.0; BANDS]; l],
        sigma: sigma.clone(),
        lat: (0..BANDS)
            .map(|b| ((b as f64 + 0.5) / BANDS as f64 - 0.5) * 180.0)
            .collect(),
        cell_eke: vec![vec![0.0; nc]; l],
        corner_cells: Vec::new(),
        cell_band: cell_band.clone(),
        seconds: 0.0,
    };
    for v in 0..core.mesh.vertices {
        if core.mesh.vert_weight[v][3] == 0.0 {
            for c in 0..3 {
                acc.corner_cells.push(core.mesh.vert_cells[v][c] as usize);
            }
        }
    }
    let mut band_area = vec![0.0; BANDS];
    for i in 0..nc {
        band_area[cell_band[i]] += core.mesh.cell_area[i];
    }
    let steps = (days * DAY / dt).round() as usize;
    let every = (0.25 * DAY / dt).round().max(1.0) as usize;
    let mut samples = 0.0;
    for s in 1..=steps {
        core.step(dt);
        hs.apply(&mut core, dt);
        if s as f64 * dt / DAY >= discard && s % every == 0 {
            samples += 1.0;
            for k in 0..l {
                let w = core.wind(k);
                let u: Vec<f64> = (0..nc).map(|i| dot(w[i], east[i])).collect();
                let v: Vec<f64> = (0..nc).map(|i| dot(w[i], north[i])).collect();
                let (mut mu, mut mv, mut mt) =
                    (vec![0.0; BANDS], vec![0.0; BANDS], vec![0.0; BANDS]);
                for i in 0..nc {
                    let (b, a) = (cell_band[i], core.mesh.cell_area[i]);
                    mu[b] += a * u[i];
                    mv[b] += a * v[i];
                    mt[b] += a * core.s.t[k * nc + i];
                }
                for b in 0..BANDS {
                    mu[b] /= band_area[b];
                    mv[b] /= band_area[b];
                    mt[b] /= band_area[b];
                    acc.u[k][b] += mu[b];
                    acc.t[k][b] += mt[b];
                }
                for i in 0..nc {
                    let (b, a) = (
                        cell_band[i],
                        core.mesh.cell_area[i] / band_area[cell_band[i]],
                    );
                    let (du, dv) = (u[i] - mu[b], v[i] - mv[b]);
                    let e = 0.5 * (du * du + dv * dv);
                    acc.eke[k][b] += a * e;
                    acc.ehf[k][b] += a * dv * (core.s.t[k * nc + i] - mt[b]);
                    acc.cell_eke[k][i] += e;
                }
            }
        }
        if s % (50.0 * DAY / dt) as usize == 0 {
            println!(
                "day {:.0}: max wind {:.1} m/s, {:.0} s",
                s as f64 * dt / DAY,
                core.max_wind(),
                t0.elapsed().as_secs_f64()
            );
            assert!(core.max_wind() < 150.0, "blew up");
        }
    }
    for k in 0..l {
        for b in 0..BANDS {
            acc.u[k][b] /= samples;
            acc.t[k][b] /= samples;
            acc.eke[k][b] /= samples;
            acc.ehf[k][b] /= samples;
        }
        for x in acc.cell_eke[k].iter_mut() {
            *x /= samples;
        }
    }
    acc.seconds = t0.elapsed().as_secs_f64();
    acc
}

/// The peak of the zonal-mean wind in each hemisphere: the value, the
/// latitude, and σ.
pub fn jets(m: &Means) -> [(f64, f64, f64); 2] {
    let mut best = [(f64::MIN, 0.0, 0.0); 2];
    for k in 0..m.sigma.len() {
        for b in 0..BANDS {
            let h = usize::from(m.lat[b] > 0.0);
            if m.u[k][b] > best[h].0 {
                best[h] = (m.u[k][b], m.lat[b], m.sigma[k]);
            }
        }
    }
    best
}

/// The mean eddy kinetic energy of the cells at the cube corners against
/// the mean of all cells in the same bands, at level `k`.
pub fn corner_ratio(m: &Means, k: usize) -> f64 {
    let mut num = 0.0;
    let mut den = 0.0;
    for &c in &m.corner_cells {
        let b = m.cell_band[c];
        let (mut s, mut n) = (0.0, 0.0);
        for (i, &bi) in m.cell_band.iter().enumerate() {
            if bi == b {
                s += m.cell_eke[k][i];
                n += 1.0;
            }
        }
        num += m.cell_eke[k][c];
        den += s / n;
    }
    num / den
}

pub fn write_tsv(m: &Means, name: &str) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/proto/core/hs");
    std::fs::create_dir_all(&dir).unwrap();
    let mut out = String::from("sigma\tlat\tu\tT\teke\tehf\n");
    for k in 0..m.sigma.len() {
        for b in 0..BANDS {
            writeln!(
                out,
                "{:.4}\t{:.2}\t{:.4}\t{:.3}\t{:.4}\t{:.4}",
                m.sigma[k], m.lat[b], m.u[k][b], m.t[k][b], m.eke[k][b], m.ehf[k][b]
            )
            .unwrap();
        }
    }
    std::fs::write(dir.join(format!("{name}.tsv")), out).unwrap();
}

fn threads() -> usize {
    std::env::var("HS_THREADS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4)
}

fn report(name: &str, m: &Means) {
    let j = jets(m);
    println!(
        "{name}: south jet {:.1} m/s at {:.1} deg, sigma {:.3}; north jet {:.1} m/s at {:.1} deg, sigma {:.3}; {:.0} s",
        j[0].0, j[0].1, j[0].2, j[1].0, j[1].1, j[1].2, m.seconds
    );
    let mid = (0..m.sigma.len())
        .min_by(|&a, &b| {
            (m.sigma[a] - 0.5)
                .abs()
                .total_cmp(&(m.sigma[b] - 0.5).abs())
        })
        .unwrap();
    let low = (0..m.sigma.len())
        .min_by(|&a, &b| {
            (m.sigma[a] - 0.8)
                .abs()
                .total_cmp(&(m.sigma[b] - 0.8).abs())
        })
        .unwrap();
    println!(
        "{name}: corner eddy kinetic energy against the band mean: sigma {:.2}: {:.3}, sigma {:.2}: {:.3}",
        m.sigma[mid],
        corner_ratio(m, mid),
        m.sigma[low],
        corner_ratio(m, low)
    );
    let peak = (0..m.sigma.len())
        .map(|k| m.eke[k].iter().cloned().fold(0.0, f64::max))
        .fold(0.0, f64::max);
    println!("{name}: peak zonal-mean eddy kinetic energy {peak:.1} J/kg");
}

#[test]
#[ignore = "manual"]
fn manual_held_suarez_cs32_l20() {
    let m = run(32, hs_levels(20), threads(), 1000.0, 200.0, 1200.0);
    write_tsv(&m, "cs32_l20");
    report("HS cs32 L20", &m);
    let j = jets(&m);
    for (h, name) in ["south", "north"].iter().enumerate() {
        assert!(
            (28.0..=32.0).contains(&j[h].0),
            "{name} jet {} m/s, expected 28 to 32",
            j[h].0
        );
        assert!(
            (40.0..=50.0).contains(&j[h].1.abs()),
            "{name} jet at {} deg, expected 40 to 50",
            j[h].1
        );
        assert!(
            (0.2..=0.3).contains(&j[h].2),
            "{name} jet at sigma {}, expected 0.2 to 0.3",
            j[h].2
        );
    }
    assert!((j[0].0 - j[1].0).abs() < 2.0, "the hemispheres differ");
    let mid = (0..20).find(|&k| m.sigma[k] > 0.5).unwrap() - 1;
    let ratio = corner_ratio(&m, mid);
    assert!(ratio < 1.25, "corner imprint {ratio}");
}

#[test]
#[ignore = "manual"]
fn manual_held_suarez_jets_l12() {
    let m = run(32, hs_levels(12), threads(), 600.0, 200.0, 1200.0);
    write_tsv(&m, "cs32_l12");
    report("HS cs32 L12", &m);
}

#[test]
#[ignore = "manual"]
fn manual_held_suarez_jets_l16() {
    let m = run(32, hs_levels(16), threads(), 600.0, 200.0, 1200.0);
    write_tsv(&m, "cs32_l16");
    report("HS cs32 L16", &m);
}
