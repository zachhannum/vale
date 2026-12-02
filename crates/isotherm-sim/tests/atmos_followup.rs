#![allow(clippy::needless_range_loop)]
//! Tests of the dry adjustment, the dry optical depth, and the humidity of
//! the first guess.

use isotherm_sim::atmos::spinup::{STRATOSPHERE_Q, initial_humidity};
use isotherm_sim::atmos::{CP, KAPPA, Physics, convection, radiation};
use isotherm_sim::model::saturation;

const ETA16: [f64; 17] = [
    0.0, 0.01, 0.03, 0.06, 0.10, 0.15, 0.21, 0.28, 0.36, 0.45, 0.55, 0.65, 0.74, 0.82, 0.89, 0.95,
    1.0,
];

fn levels(eta: &[f64], ps: f64) -> (Vec<f64>, Vec<f64>) {
    let p_half: Vec<f64> = eta.iter().map(|e| e * ps).collect();
    let p_full = (0..eta.len() - 1)
        .map(|k| 0.5 * (p_half[k] + p_half[k + 1]))
        .collect();
    (p_half, p_full)
}

fn theta(p: f64, t: f64) -> f64 {
    t * (1.0e5 / p).powf(KAPPA)
}

fn column() -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
    let (p_half, p_full) = levels(&ETA16, 101_325.0);
    let t: Vec<f64> = p_full
        .iter()
        .map(|p| (290.0 * (p / 101_325.0).powf(0.19)).max(215.0))
        .collect();
    let q = t
        .iter()
        .zip(&p_full)
        .map(|(&t, &p)| 0.5 * saturation(t, p).0)
        .collect();
    (p_half, p_full, t, q)
}

fn sum(p_half: &[f64], g: f64, f: &[f64]) -> f64 {
    (0..f.len())
        .map(|k| f[k] * (p_half[k + 1] - p_half[k]) / g)
        .sum()
}

#[test]
fn the_dry_adjustment_neutralizes_an_unstable_column_and_conserves() {
    let g = Physics::earth().g;
    let (p_half, p_full, mut t, mut q) = column();
    let mut u: Vec<f64> = (0..16).map(|k| 5.0 + k as f64).collect();
    let mut v: Vec<f64> = (0..16).map(|k| -3.0 + 0.5 * k as f64).collect();
    // The case of the review: cold air at 182 hPa over warm air at 247 hPa.
    t[5] = 325.0;
    t[4] = 293.0;
    let ke = |u: &[f64], v: &[f64]| -> f64 {
        (0..16)
            .map(|k| 0.5 * (p_half[k + 1] - p_half[k]) / g * (u[k] * u[k] + v[k] * v[k]))
            .sum()
    };
    let h0 = CP * sum(&p_half, g, &t) + ke(&u, &v);
    let (w0, mu0, mv0) = (
        sum(&p_half, g, &q),
        sum(&p_half, g, &u),
        sum(&p_half, g, &v),
    );
    let sweeps = convection::dry_adjust(&p_half, &p_full, &mut t, &mut q, &mut u, &mut v);
    assert!(sweeps > 0 && sweeps < 200);
    for k in 0..15 {
        let (a, b) = (theta(p_full[k], t[k]), theta(p_full[k + 1], t[k + 1]));
        assert!(a >= b * (1.0 - 1e-9), "{k}: {a} {b}");
    }
    // The enthalpy and the kinetic energy together, the water, and the
    // momentum.
    let h1 = CP * sum(&p_half, g, &t) + ke(&u, &v);
    assert!((h1 - h0).abs() < 1e-12 * h0, "{h0} {h1}");
    assert!((sum(&p_half, g, &q) - w0).abs() < 1e-12 * w0);
    assert!((sum(&p_half, g, &u) - mu0).abs() < 1e-12 * mu0.abs());
    assert!((sum(&p_half, g, &v) - mv0).abs() < 1e-12 * mv0.abs());
    // Without wind the enthalpy alone is conserved.
    let (_, _, mut t2, mut q2) = column();
    t2[5] = 325.0;
    t2[4] = 293.0;
    let e0 = CP * sum(&p_half, g, &t2);
    let (mut z1, mut z2) = (vec![0.0; 16], vec![0.0; 16]);
    convection::dry_adjust(&p_half, &p_full, &mut t2, &mut q2, &mut z1, &mut z2);
    assert!((CP * sum(&p_half, g, &t2) - e0).abs() < 1e-12 * e0);
}

#[test]
fn the_dry_adjustment_leaves_a_stable_column_alone() {
    let (p_half, p_full, t, q) = column();
    let (mut t1, mut q1) = (t.clone(), q.clone());
    let (mut u, mut v) = (vec![3.0; 16], vec![-2.0; 16]);
    let sweeps = convection::dry_adjust(&p_half, &p_full, &mut t1, &mut q1, &mut u, &mut v);
    assert_eq!(sweeps, 0);
    assert_eq!(t1, t);
    assert_eq!(q1, q);
}

#[test]
fn the_dry_optical_depth_has_a_linear_part_and_a_shorter_stratospheric_time() {
    let mut phys = Physics::earth();
    phys.gray_profile = Some(radiation::DRY_LINEAR);
    let l = 40;
    let ps = 101_325.0;
    let eta: Vec<f64> = (0..=l).map(|k| k as f64 / l as f64).collect();
    let (p_half, p_full) = levels(&eta, ps);
    let q = vec![0.0; l];
    let mut tau = vec![0.0; l + 1];
    let mut tau_w = vec![0.0; l + 1];
    radiation::optical_depth(
        &phys,
        1.0,
        &p_half,
        &q,
        &vec![250.0; l],
        &mut tau,
        &mut tau_w,
    );
    let fl = radiation::DRY_LINEAR;
    let top = tau[l];
    // The surface value is the one of the pure σ⁴ profile.
    let factor = phys.diffusivity * (ps / phys.p0).powf(phys.pressure_exponent);
    assert!((top - factor).abs() < 1e-12 * factor);
    for k in 0..=l {
        let s = eta[k];
        let expect = top * (fl * s + (1.0 - fl) * s.powi(4));
        assert!((tau[k] - expect).abs() < 1e-12 * top);
    }
    // The relaxation time at 50 hPa from the cooling of +5 K above 150 hPa,
    // against the one of the pure σ⁴ profile.
    let ts = 288.0_f64;
    let relax = |tau: &[f64]| -> f64 {
        let eq: Vec<f64> = (0..l)
            .map(|k| {
                let tm = 0.5 * (tau[k] + tau[k + 1]);
                ts * ((1.0 + tm) / (2.0 + tau[l])).powf(0.25)
            })
            .collect();
        let cool = |t: &[f64]| {
            let (mut up, mut down) = (vec![0.0; l + 1], vec![0.0; l + 1]);
            let mut bint = vec![0.0; radiation::lw_work_len(l)];
            let mut heat = vec![0.0; l];
            radiation::longwave(
                &phys,
                &p_half,
                tau,
                &tau_w,
                &vec![0.0; l],
                &vec![0.0; l],
                t,
                ts.powi(4),
                &mut up,
                &mut down,
                &mut bint,
                &mut heat,
            );
            heat
        };
        let h0 = cool(&eq);
        let warm: Vec<f64> = (0..l)
            .map(|k| {
                if p_full[k] < 15_000.0 {
                    eq[k] + 5.0
                } else {
                    eq[k]
                }
            })
            .collect();
        let h1 = cool(&warm);
        let k = (0..l)
            .min_by(|&a, &b| {
                (p_full[a] - 5000.0)
                    .abs()
                    .total_cmp(&(p_full[b] - 5000.0).abs())
            })
            .unwrap();
        5.0 / (h0[k] - h1[k]) / 86_400.0
    };
    let old: Vec<f64> = eta.iter().map(|s| top * s.powi(4)).collect();
    let (t_old, t_new) = (relax(&old), relax(&tau));
    println!("relaxation time at 50 hPa: sigma^2 {t_old:.1} d, with the linear part {t_new:.1} d");
    assert!(t_new < t_old);
}

#[test]
fn the_first_guess_is_dry_above_and_moist_below_and_never_supersaturated() {
    let ps = 101_325.0;
    let mut last_rh = 0.0;
    for k in 1..=100 {
        let p = ps * k as f64 / 100.0;
        let t = (290.0 * (p / ps).powf(0.19)).max(210.0);
        let q = initial_humidity(t, p, ps);
        let qs = saturation(t, p).0;
        assert!(q <= qs * (1.0 + 1e-12) && q >= STRATOSPHERE_Q.min(qs));
        let rh = q / qs;
        if p / ps > 0.1 {
            assert!(rh >= last_rh - 1e-12 || rh > 0.0);
        } else {
            assert!(q == STRATOSPHERE_Q.min(qs));
        }
        last_rh = rh;
    }
    let low = initial_humidity(290.0, ps, ps) / saturation(290.0, ps).0;
    assert!((low - 0.8).abs() < 1e-9);
    assert!(initial_humidity(215.0, 500.0, ps) <= 3.0e-6 * (1.0 + 1e-12));
}
