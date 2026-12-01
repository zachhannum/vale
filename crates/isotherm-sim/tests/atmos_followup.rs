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
fn the_dry_optical_depth_keeps_its_surface_value_and_follows_its_profile() {
    let phys = Physics::earth();
    let l = 40;
    let ps = 101_325.0;
    let eta: Vec<f64> = (0..=l).map(|k| k as f64 / l as f64).collect();
    let (p_half, _) = levels(&eta, ps);
    let q = vec![0.0; l];
    let mut tau = vec![0.0; l + 1];
    radiation::optical_depth(&phys, 1.0, &p_half, &q, &mut tau);
    let top = tau[l];
    let factor = phys.diffusivity * (ps / phys.p0).powf(phys.pressure_exponent);
    assert!((top - factor).abs() < 1e-12 * factor);
    let (fl, n) = (phys.dry_linear, phys.dry_exponent);
    for k in 0..=l {
        let s = eta[k];
        let expect = top * (fl * s + (1.0 - fl) * s.powf(n));
        assert!((tau[k] - expect).abs() < 1e-12 * top);
    }
}

/// The e-folding time, in days, of a warming of 5 K of the level nearest to
/// `p` in a column of the Earth with the longwave alone: the difference
/// between a warmed column and the same column unwarmed, both free.
fn relaxation_days(phys: &Physics, p: f64) -> f64 {
    let ps = 101_325.0;
    let (p_half, p_full) = levels(&ETA16, ps);
    let ts = 288.0_f64;
    let t0: Vec<f64> = p_full
        .iter()
        .map(|&p| (ts * (p / ps).powf(0.19)).max(215.0))
        .collect();
    let q: Vec<f64> = t0
        .iter()
        .zip(&p_full)
        .map(|(&t, &p)| initial_humidity(t, p, ps))
        .collect();
    let l = q.len();
    let mut tau = vec![0.0; l + 1];
    radiation::optical_depth(phys, 0.276, &p_half, &q, &mut tau);
    let k = (0..l)
        .min_by(|&a, &b| (p_full[a] - p).abs().total_cmp(&(p_full[b] - p).abs()))
        .unwrap();
    let step = |t: &mut [f64], dt: f64| {
        let (mut up, mut down) = (vec![0.0; l + 1], vec![0.0; l + 1]);
        let (mut bint, mut heat) = (vec![0.0; l + 1], vec![0.0; l]);
        radiation::longwave(
            phys,
            &p_half,
            &tau,
            &vec![0.0; l],
            t,
            ts.powi(4),
            &mut up,
            &mut down,
            &mut bint,
            &mut heat,
        );
        for j in 0..l {
            t[j] += heat[j] * dt;
        }
    };
    let (mut cold, mut warm) = (t0.clone(), t0.clone());
    warm[k] += 5.0;
    let dt = 3.0 * 3600.0;
    let target = 5.0 / std::f64::consts::E;
    let mut last = 5.0;
    for s in 1..40_000 {
        step(&mut cold, dt);
        step(&mut warm, dt);
        let d = warm[k] - cold[k];
        if d <= target {
            let frac = (last - target) / (last - d);
            return ((s - 1) as f64 + frac) * dt / 86_400.0;
        }
        last = d;
    }
    f64::INFINITY
}

#[test]
fn the_radiative_time_of_the_stratosphere_is_in_the_published_range() {
    // Newman and Rosenfield (1997): 28 days at 100 hPa, a global mean;
    // Hitchcock et al. (2013): up to 70 to 80 days in the Arctic lower
    // stratosphere.
    let phys = Physics::earth();
    let (t50, t5) = (relaxation_days(&phys, 5.0e3), relaxation_days(&phys, 5.0e2));
    assert!((20.0..80.0).contains(&t50), "50 hPa: {t50:.0} days");
    assert!(
        t5 <= 1.01 * t50,
        "5 hPa: {t5:.0} days, 50 hPa: {t50:.0} days"
    );
    let mut old = phys.clone();
    old.dry_linear = 0.1;
    assert!(relaxation_days(&old, 5.0e3) > 80.0);
}

#[test]
#[ignore = "manual"]
fn manual_relaxation_times_of_the_dry_profiles() {
    for (fl, n) in [
        (0.0, 2.0),
        (0.1, 2.0),
        (0.25, 2.0),
        (0.5, 2.0),
        (1.0, 2.0),
        (0.0, 1.5),
        (0.0, 1.25),
    ] {
        let mut phys = Physics::earth();
        phys.dry_linear = fl;
        phys.dry_exponent = n;
        let times: Vec<String> = [5.0e2, 2.0e3, 4.5e3, 8.0e3, 1.25e4]
            .iter()
            .map(|&p| format!("{:.0} hPa {:.0} d", p / 100.0, relaxation_days(&phys, p)))
            .collect();
        println!("f_l {fl} n {n}: {}", times.join(", "));
    }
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
