#![allow(clippy::needless_range_loop)]
//! Tests of the column physics of `atmos`: single columns, no dynamics.

use isotherm_sim::atmos::boundary::{self, BoundaryIn};
use isotherm_sim::atmos::clouds::{self, CloudIn};
use isotherm_sim::atmos::radiation;
use isotherm_sim::atmos::{
    CP, Cache, ColumnIn, ColumnOut, ColumnState, Physics, SIGMA, Scratch, TILES, Tile,
    condensation, convection, geopotential, step_column,
};
use isotherm_sim::model::saturation;

const ETA16: [f64; 17] = [
    0.0, 0.01, 0.03, 0.06, 0.10, 0.15, 0.21, 0.28, 0.36, 0.45, 0.55, 0.65, 0.74, 0.82, 0.89, 0.95,
    1.0,
];

/// The pressures of the half levels and the levels for the sigma levels `eta`.
fn levels(eta: &[f64], ps: f64) -> (Vec<f64>, Vec<f64>) {
    let p_half: Vec<f64> = eta.iter().map(|e| e * ps).collect();
    let p_full = (0..eta.len() - 1)
        .map(|k| 0.5 * (p_half[k] + p_half[k + 1]))
        .collect();
    (p_half, p_full)
}

/// A column of the Earth: 6.5 K/km below 215 K, relative humidity `rh`.
fn earth_column(rh: f64, t_surface: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
    let (p_half, p_full) = levels(&ETA16, 101_325.0);
    let t: Vec<f64> = p_full
        .iter()
        .map(|p| (t_surface * (p / 101_325.0).powf(0.19)).max(215.0))
        .collect();
    let q = t
        .iter()
        .zip(&p_full)
        .map(|(&t, &p)| rh * saturation(t, p).0)
        .collect();
    (p_half, p_full, t, q)
}

/// A convecting column: the temperature is `offset` under the pseudo-adiabat
/// of a parcel of the lowest level above the lifting level, and the relative
/// humidity is `rh`.
fn convecting_with(
    phys: &Physics,
    t_surface: f64,
    rh: f64,
    offset: f64,
) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>, Scratch) {
    let (p_half, p_full, mut t, mut q) = earth_column(0.9, t_surface);
    let scratch = scratch_for(&p_half, &t, 0.0);
    let (mut t_ref, mut q_par) = (vec![0.0; 16], vec![0.0; 16]);
    convection::parcel(phys, &p_full, &scratch.phi, &t, &q, &mut t_ref, &mut q_par);
    for k in 0..16 {
        if k < 15 {
            t[k] = t_ref[k] - offset;
            q[k] = rh * saturation(t[k], p_full[k]).0;
        }
    }
    let scratch = scratch_for(&p_half, &t, 0.0);
    (p_half, p_full, t, q, scratch)
}

fn convecting_column(phys: &Physics) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>, Scratch) {
    convecting_with(phys, 302.0, 0.9, 1.0)
}

/// The column integral of `c_p T + L_v q`, in J/m².
fn moist_enthalpy(phys: &Physics, p_half: &[f64], t: &[f64], q: &[f64]) -> f64 {
    (0..t.len())
        .map(|k| (CP * t[k] + phys.lv * q[k]) * (p_half[k + 1] - p_half[k]) / phys.g)
        .sum()
}

fn mass(phys: &Physics, p_half: &[f64], k: usize) -> f64 {
    (p_half[k + 1] - p_half[k]) / phys.g
}

fn scratch_for(p_half: &[f64], t: &[f64], phi_s: f64) -> Scratch {
    let mut s = Scratch::new(t.len());
    let (mut phi, mut ph) = (vec![0.0; t.len()], vec![0.0; t.len() + 1]);
    geopotential(phi_s, p_half, t, &mut phi, &mut ph);
    s.phi.copy_from_slice(&phi);
    s.phi_half.copy_from_slice(&ph);
    s
}

#[test]
fn the_geopotential_of_an_isothermal_column_is_hydrostatic() {
    let (p_half, _) = levels(&ETA16, 101_325.0);
    let t = vec![250.0; 16];
    let mut s = scratch_for(&p_half, &t, 1000.0);
    for k in 1..=16 {
        let exact = 1000.0 + isotherm_sim::atmos::R_D * 250.0 * (101_325.0 / p_half[k]).ln();
        assert!((s.phi_half[k] - exact).abs() < 1e-6 * exact, "{k}");
    }
    // A level lies between its half levels.
    for k in 0..16 {
        assert!(s.phi[k] <= s.phi_half[k] && s.phi[k] >= s.phi_half[k + 1]);
    }
    s.phi[0] = 0.0;
}

/// Solves `a x = b` by Gaussian elimination with partial pivoting.
fn solve_dense(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n)
            .max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))
            .unwrap();
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            for k in c..n {
                a[r][k] -= f * a[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        let s: f64 = (r + 1..n).map(|k| a[r][k] * x[k]).sum();
        x[r] = (b[r] - s) / a[r][r];
    }
    x
}

#[test]
fn gray_radiative_equilibrium_matches_the_two_stream_solution() {
    // With the surface at T_s, the equilibrium of the gray atmosphere is
    // T⁴ = T_s⁴ (1 + τ) / (2 + τ_s), from σT⁴ = (U + D)/2 and U − D = F.
    let mut phys = Physics::earth();
    phys.gray_profile = Some(radiation::DRY_LINEAR);
    for (dry, ps) in [(1.0, 101_325.0), (3.0, 101_325.0), (1.0, 3.0e5)] {
        let l = 30;
        let eta: Vec<f64> = (0..=l).map(|k| k as f64 / l as f64).collect();
        let (p_half, _) = levels(&eta, ps);
        let q = vec![0.0; l];
        let cloud = vec![0.0; l];
        let mut tau = vec![0.0; l + 1];
        let mut tau_w = vec![0.0; l + 1];
        radiation::optical_depth(
            &phys,
            dry,
            &p_half,
            &q,
            &vec![250.0; l],
            &mut tau,
            &mut tau_w,
        );
        let tau_s = tau[l];
        let ts = 288.0_f64;
        let mut t = vec![250.0; l];
        let (mut up, mut down) = (vec![0.0; l + 1], vec![0.0; l + 1]);
        let mut bint = vec![0.0; radiation::lw_work_len(l)];
        // The flux divergence in W/m² of each layer for the temperatures `t`.
        let mut residual = |t: &[f64]| -> (Vec<f64>, f64) {
            let mut heat = vec![0.0; l];
            let out = radiation::longwave(
                &phys,
                &p_half,
                &tau,
                &tau_w,
                &cloud,
                &q,
                t,
                ts.powi(4),
                &mut up,
                &mut down,
                &mut bint,
                &mut heat,
            );
            let r = (0..l)
                .map(|k| heat[k] * CP * (p_half[k + 1] - p_half[k]) / phys.g)
                .collect();
            (r, out.olr)
        };
        // Newton's method with a finite-difference Jacobian.
        for _ in 0..60 {
            let (r0, _) = residual(&t);
            let mut jac = vec![vec![0.0; l]; l];
            for j in 0..l {
                let mut tj = t.clone();
                tj[j] += 1e-3;
                let (r1, _) = residual(&tj);
                for i in 0..l {
                    jac[i][j] = (r1[i] - r0[i]) / 1e-3;
                }
            }
            let dt = solve_dense(jac, r0.iter().map(|x| -x).collect());
            for k in 0..l {
                t[k] += dt[k].clamp(-20.0, 20.0);
            }
        }
        let olr = residual(&t).1;
        let mut worst: f64 = 0.0;
        for k in 0..l {
            let tm = 0.5 * (tau[k] + tau[k + 1]);
            let exact = ts * ((1.0 + tm) / (2.0 + tau_s)).powf(0.25);
            worst = worst.max((t[k] - exact).abs());
        }
        let analytic = 2.0 * SIGMA * ts.powi(4) / (2.0 + tau_s);
        assert!(worst < 0.5, "tau_s {tau_s}: {worst} K");
        assert!((olr - analytic).abs() < 1e-2 * analytic, "{olr} {analytic}");
    }
}

/// The clear-sky OLR of the column of the Earth at `t_surface`, with the
/// relative humidity `rh` below the tropopause (the 215 K floor).
fn clear_olr(rh: f64, t_surface: f64) -> f64 {
    let phys = Physics::earth();
    let (p_half, _, t, q) = earth_column(rh, t_surface);
    let mut tau = vec![0.0; 17];
    let mut tau_w = vec![0.0; 17];
    radiation::optical_depth(&phys, 0.276, &p_half, &q, &t, &mut tau, &mut tau_w);
    let (mut up, mut down, mut bint) = (
        vec![0.0; 17],
        vec![0.0; 17],
        vec![0.0; radiation::lw_work_len(16)],
    );
    let mut heat = vec![0.0; 16];
    radiation::longwave(
        &phys,
        &p_half,
        &tau,
        &tau_w,
        &[0.0; 16],
        &q,
        &t,
        t_surface.powi(4),
        &mut up,
        &mut down,
        &mut bint,
        &mut heat,
    )
    .olr
}

#[test]
fn the_optical_depth_follows_byrne_and_ogorman() {
    // τ_s = a μ + b g W / p_s, and μ scales the part without water.
    let phys = Physics::earth();
    let (p_half, _) = levels(&ETA16, 101_325.0);
    let q = vec![25.0 * phys.g / 101_325.0; 16];
    let t = vec![260.0; 16];
    let w = radiation::column_water(&q, &p_half, phys.g);
    assert!((w - 25.0).abs() < 1e-9);
    let (mut tau, mut tau_w) = (vec![0.0; 17], vec![0.0; 17]);
    radiation::optical_depth(&phys, 0.276, &p_half, &q, &t, &mut tau, &mut tau_w);
    let expect = 0.8678 + 1997.9 * phys.g * w / 101_325.0;
    assert!(
        (tau[16] - expect).abs() < 1e-9 * expect,
        "{} {expect}",
        tau[16]
    );
    assert!(tau.windows(2).all(|w| w[1] >= w[0]));
    assert_eq!(tau[0], 0.0);
    let dry = vec![0.0; 16];
    radiation::optical_depth(&phys, 0.552, &p_half, &dry, &t, &mut tau, &mut tau_w);
    assert!((tau[16] - 2.0 * 0.8678).abs() < 1e-12);
    assert!(tau_w.iter().all(|&x| x == 0.0));
}

#[test]
fn the_window_depth_is_the_continuum_of_williams() {
    // At 260 K and a vapor pressure of the reference the layer has
    // D κ q δp / g with κ = 0.004 m2/kg.
    let phys = Physics::earth();
    let p_half = [90_000.0, 100_000.0];
    let pv = 223.85;
    let p = 95_000.0;
    let q = [0.622 * pv / (p - 0.378 * pv)];
    let (mut tau, mut tau_w) = (vec![0.0; 2], vec![0.0; 2]);
    radiation::optical_depth(&phys, 0.276, &p_half, &q, &[260.0], &mut tau, &mut tau_w);
    let expect = 1.5 * 0.004 * q[0] * 10_000.0 / phys.g;
    assert!(
        (tau_w[1] - expect).abs() < 1e-9 * expect,
        "{} {expect}",
        tau_w[1]
    );
    // 20 K colder: exp(0.4) more.
    radiation::optical_depth(&phys, 0.276, &p_half, &q, &[240.0], &mut tau, &mut tau_w);
    assert!((tau_w[1] / expect - 0.4_f64.exp()).abs() < 1e-9);
}

/// The Earth column of the longwave tests: `t_surface`, 6.5 K/km up to a
/// tropopause at 11 km, humidity `0.95` below `σ = 0.5` and falling to 0
/// at the top.
fn earth_lw_column(t_surface: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let (p_half, p_full) = levels(&ETA16, 101_325.0);
    let t: Vec<f64> = p_full
        .iter()
        .map(|p| (t_surface * (p / 101_325.0).powf(0.19)).max(t_surface - 71.5))
        .collect();
    let q = (0..16)
        .map(|k| {
            let s = p_full[k] / 101_325.0;
            let rh = if s > 0.5 { 0.95 } else { 0.95 * s / 0.5 };
            rh * saturation(t[k], p_full[k]).0
        })
        .collect();
    (p_half, t, q)
}

/// The clear-sky fluxes of the Earth column at `t_surface`: the OLR and the
/// downward longwave at the ground.
fn earth_lw(t_surface: f64) -> (f64, f64) {
    let phys = Physics::earth();
    let (p_half, t, q) = earth_lw_column(t_surface);
    let (mut tau, mut tau_w) = (vec![0.0; 17], vec![0.0; 17]);
    radiation::optical_depth(
        &phys,
        radiation::DRY_EARTH,
        &p_half,
        &q,
        &t,
        &mut tau,
        &mut tau_w,
    );
    let (mut up, mut down, mut work) = (
        vec![0.0; 17],
        vec![0.0; 17],
        vec![0.0; radiation::lw_work_len(16)],
    );
    let mut heat = vec![0.0; 16];
    let out = radiation::longwave(
        &phys,
        &p_half,
        &tau,
        &tau_w,
        &[0.0; 16],
        &q,
        &t,
        t_surface.powi(4),
        &mut up,
        &mut down,
        &mut work,
        &mut heat,
    );
    (out.olr, out.down_surface)
}

#[test]
fn the_clear_sky_fluxes_of_the_earth_column_are_near_the_observed() {
    let (olr, down) = earth_lw(288.0);
    println!("clear-sky OLR {olr:.1}, downward at the ground {down:.1} W/m2");
    assert!((260.0..=280.0).contains(&olr), "{olr}");
    assert!((295.0..=320.0).contains(&down), "{down}");
}

#[test]
fn the_clear_sky_feedback_at_fixed_humidity_is_near_two_and_falls_in_the_warm() {
    let cool = (earth_lw(288.0).0 - earth_lw(280.0).0) / 8.0;
    let warm = (earth_lw(310.0).0 - earth_lw(300.0).0) / 10.0;
    println!("dOLR/dTs at fixed RH: {cool:.2} (280-288 K), {warm:.2} (300-310 K) W/m2/K");
    assert!((1.6..=2.6).contains(&cool), "{cool}");
    assert!(warm < cool, "{warm} {cool}");
}

#[test]
fn the_window_share_is_the_planck_integral() {
    // A fine trapezoid of π B_ν over 833.33 to 1250 cm⁻¹, and over the
    // ozone band of 980 to 1100 cm⁻¹.
    for (t, ozone) in [200.0_f64, 230.0, 260.0, 288.0, 310.0, 330.0]
        .into_iter()
        .flat_map(|t| [(t, false), (t, true)])
    {
        let n = 20_000;
        let (lo, hi) = if ozone {
            (98_000.0, 110_000.0)
        } else {
            (1.0e6 / 12.0, 1.0e6 / 8.0)
        };
        let h = (hi - lo) / n as f64;
        let f =
            |nu: f64| 3.741_771_852e-16 * nu.powi(3) / ((1.438_776_877e-2 * nu / t).exp() - 1.0);
        let fine: f64 = (0..n)
            .map(|i| 0.5 * h * (f(lo + i as f64 * h) + f(lo + (i + 1) as f64 * h)))
            .sum::<f64>()
            / (SIGMA * t.powi(4));
        let fast = if ozone {
            radiation::ozone_share(t)
        } else {
            radiation::window_share(t)
        };
        assert!((fast - fine).abs() < 2e-3 * fine, "{t} K: {fast} {fine}");
    }
}

#[test]
fn the_bands_of_the_emission_sum_to_the_black_body() {
    // A column with no water and no gray absorber: the OLR is σ T_s⁴ less
    // what the ozone takes from its band.
    let phys = Physics::earth();
    let (p_half, _) = levels(&ETA16, 101_325.0);
    let (tau, tau_w) = (vec![0.0; 17], vec![0.0; 17]);
    let (mut up, mut down, mut work) = (
        vec![0.0; 17],
        vec![0.0; 17],
        vec![0.0; radiation::lw_work_len(16)],
    );
    let mut heat = vec![0.0; 16];
    let out = radiation::longwave(
        &phys,
        &p_half,
        &tau,
        &tau_w,
        &[0.0; 16],
        &[0.0; 16],
        &[250.0; 16],
        300.0_f64.powi(4),
        &mut up,
        &mut down,
        &mut work,
        &mut heat,
    );
    let exact = SIGMA * 300.0_f64.powi(4);
    let band = exact * radiation::ozone_share(300.0);
    assert!(
        out.olr < exact - 0.1 * band && out.olr > exact - band,
        "{} {exact} {band}",
        out.olr
    );
}

#[test]
fn a_thin_layer_at_the_top_of_the_clear_column_relaxes_to_the_skin_temperature() {
    // The top layer, 5 hPa thick, at rest: the temperature at which it
    // neither heats nor cools, found by bisection.
    let phys = Physics::earth();
    let eta = [
        0.0, 0.005, 0.03, 0.06, 0.10, 0.15, 0.21, 0.28, 0.36, 0.45, 0.55, 0.65, 0.74, 0.82, 0.89,
        0.95, 1.0,
    ];
    let (p_half, p_full) = levels(&eta, 101_325.0);
    let mut t: Vec<f64> = p_full
        .iter()
        .map(|p| (288.0 * (p / 101_325.0).powf(0.19)).max(216.5))
        .collect();
    let q: Vec<f64> = (0..16)
        .map(|k| {
            let s = p_full[k] / 101_325.0;
            let rh = if s > 0.5 { 0.95 } else { 0.95 * s / 0.5 };
            rh * saturation(t[k], p_full[k]).0
        })
        .collect();
    let (mut tau, mut tau_w) = (vec![0.0; 17], vec![0.0; 17]);
    let (mut up, mut down, mut work) = (
        vec![0.0; 17],
        vec![0.0; 17],
        vec![0.0; radiation::lw_work_len(16)],
    );
    let mut heat = vec![0.0; 16];
    let (mut lo, mut hi) = (100.0, 300.0);
    for _ in 0..50 {
        let mid = 0.5 * (lo + hi);
        t[0] = mid;
        radiation::optical_depth(
            &phys,
            radiation::DRY_EARTH,
            &p_half,
            &q,
            &t,
            &mut tau,
            &mut tau_w,
        );
        radiation::longwave(
            &phys,
            &p_half,
            &tau,
            &tau_w,
            &[0.0; 16],
            &q,
            &t,
            288.0_f64.powi(4),
            &mut up,
            &mut down,
            &mut work,
            &mut heat,
        );
        if heat[0] > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    println!("the top layer relaxes to {lo:.1} K");
    assert!((190.0..=230.0).contains(&lo), "{lo}");
}

#[test]
fn a_moister_column_has_a_smaller_olr() {
    let dry = clear_olr(0.8, 288.0);
    let moist = clear_olr(1.6, 288.0);
    println!("OLR at RH 0.8 and 1.6: {dry:.1} {moist:.1}");
    assert!(moist < dry);
}

/// A thin layer emits `2 Δτ σT⁴` of its own temperature, whatever the
/// temperature of the layers next to it, so a cold layer between warm ones
/// warms toward the skin temperature. The column is the polar night of the
/// coupled Earth where the stratosphere fell to 45 K.
#[test]
fn a_cold_thin_layer_between_warm_ones_warms() {
    let phys = Physics {
        ozone_lw: 0.0,
        ..Physics::earth()
    };
    let (p_half, _) = levels(&ETA16, 101_887.0);
    let mut t = vec![
        303.6, 344.7, 344.3, 111.7, 224.8, 203.0, 252.1, 225.2, 248.9, 243.5, 246.7, 247.1, 249.2,
        249.6, 254.1, 257.5,
    ];
    let q = vec![
        3.1e-3, 2.1e-3, 1.2e-3, 1.1e-5, 2.1e-6, 2.6e-6, 2.5e-5, 7.4e-5, 3.9e-4, 4.4e-4, 4.6e-4,
        5.0e-4, 2.9e-4, 3.2e-4, 4.9e-4, 1.1e-3,
    ];
    let cloud = vec![0.0; 16];
    let mut tau = vec![0.0; 17];
    let mut tau_w = vec![0.0; 17];
    radiation::optical_depth(&phys, 0.276, &p_half, &q, &t, &mut tau, &mut tau_w);
    // The window band is open, so the layer absorbs in the other band only.
    tau_w.iter_mut().for_each(|x| *x = 0.0);
    let (mut up, mut down, mut bint) = (
        vec![0.0; 17],
        vec![0.0; 17],
        vec![0.0; radiation::lw_work_len(16)],
    );
    let mut heat = vec![0.0; 16];
    let mut solve = |t: &[f64], heat: &mut [f64]| {
        radiation::longwave(
            &phys,
            &p_half,
            &tau,
            &tau_w,
            &cloud,
            &q,
            t,
            250.0_f64.powi(4),
            &mut up,
            &mut down,
            &mut bint,
            heat,
        );
        (up.clone(), down.clone())
    };
    let (up0, down0) = solve(&t, &mut heat);
    assert!(heat[3] > 0.0, "{} K/day", heat[3] * 86_400.0);
    // In the thin limit the heating is `Δτ (U + D − 2 B)` of the layer, for
    // the other band: the window band passes the light of the ground.
    let window = SIGMA * 250.0_f64.powi(4) * radiation::window_share(250.0);
    for k in 3..6 {
        let dtau = tau[k + 1] - tau[k];
        let b = SIGMA * t[k].powi(4) * (1.0 - radiation::window_share(t[k]));
        let thin = dtau * (up0[k + 1] - window + down0[k] - 2.0 * b) * phys.g
            / (CP * (p_half[k + 1] - p_half[k]));
        assert!(
            (heat[k] - thin).abs() < 0.05 * thin.abs() + 1e-9,
            "level {k}: {} {thin}",
            heat[k]
        );
    }
    // A warmer layer emits more: the radiation damps the temperature of
    // each layer.
    for k in 0..16 {
        let mut warmer = heat.clone();
        t[k] += 1.0;
        solve(&t, &mut warmer);
        t[k] -= 1.0;
        assert!(warmer[k] < heat[k], "level {k}");
    }
}

/// The emissivity of a layer of cloud: `1 − exp(−τ)` of its optical depth.
fn cloud_emissivity(phys: &Physics, p_half: &[f64], q: &[f64], t: &[f64], k: usize) -> f64 {
    let mut cloud = vec![0.0; t.len()];
    cloud[k] = 1.0;
    let mut tau = vec![0.0; t.len()];
    radiation::cloud_depths(phys, p_half, q, t, &cloud, &mut tau);
    1.0 - (-tau[k]).exp()
}

/// A column with layer edges at 0, 1, ..., 8, 9.25, 10.75, and 12 km, from
/// the top down, a lapse rate of 6.5 K/km (at least 216 K), and `w` kg/m² of
/// water vapor in the lowest two layers. The layer of 1 km at the ground is
/// the last; the layer of 1.5 km centered at 10 km is `HIGH`.
const EDGES: [f64; 12] = [
    0.0, 1e3, 2e3, 3e3, 4e3, 5e3, 6e3, 7e3, 8e3, 9.25e3, 10.75e3, 12e3,
];
const HIGH: usize = 1;
fn thick_column(w: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let temp = |z: f64| (288.0 - 6.5e-3 * z).max(216.0);
    let n = EDGES.len() - 1;
    // Pressure at each edge by the hydrostatic integral, from the ground.
    let mut p_edge = vec![101_325.0; EDGES.len()];
    for i in 1..EDGES.len() {
        let zm = 0.5 * (EDGES[i] + EDGES[i - 1]);
        p_edge[i] = p_edge[i - 1] * (-9.81 * (EDGES[i] - EDGES[i - 1]) / (287.04 * temp(zm))).exp();
    }
    // Layers from the top (index 0) to the ground (index n − 1).
    let p_half: Vec<f64> = (0..=n).map(|k| p_edge[n - k]).collect();
    let t: Vec<f64> = (0..n)
        .map(|k| temp(0.5 * (EDGES[n - k] + EDGES[n - k - 1])))
        .collect();
    let mut q = vec![0.0; n];
    q[n - 1] = 1.0;
    q[n - 2] = 1.0;
    let raw: f64 = (n - 2..n).map(|k| p_half[k + 1] - p_half[k]).sum::<f64>() / 9.81;
    q.iter_mut().for_each(|x| *x *= w / raw);
    (p_half, t, q)
}

/// With the water density of CCM3, a thick cloud near the ground is black, a
/// cloud at 10 km is thin, and the cloud of a dry world is thinner than that
/// of the Earth at the same height. The water of the model is thinner.
#[test]
fn the_cloud_water_follows_ccm3() {
    let earth = Physics::earth();
    let phys = Physics {
        cloud_water: 0.21,
        ..earth.clone()
    };
    let (p_half, t, q) = thick_column(25.0);
    let low = t.len() - 1;
    let e_low = cloud_emissivity(&phys, &p_half, &q, &t, low);
    let e_high = cloud_emissivity(&phys, &p_half, &q, &t, HIGH);
    assert!(e_low > 0.95, "low {e_low}");
    assert!((0.3..0.6).contains(&e_high), "high {e_high}");
    let (_, _, q_dry) = thick_column(2.0);
    let e_dry = cloud_emissivity(&phys, &p_half, &q_dry, &t, low);
    let e_dry_high = cloud_emissivity(&phys, &p_half, &q_dry, &t, HIGH);
    assert!(e_dry < e_low, "{e_dry} {e_low}");
    assert!(e_dry_high < e_high, "{e_dry_high} {e_high}");
    let e_model = cloud_emissivity(&earth, &p_half, &q, &t, HIGH);
    assert!(e_model < e_high, "{e_model} {e_high}");
    eprintln!("eps: low {e_low:.4} high {e_high:.4} dry low {e_dry:.4} dry high {e_dry_high:.4}");
}

/// The reflectance of the clouds is the two-stream reflectance of NASA TM
/// 83901 (Sect. 2.7) of the optical depth `3 CWP / (2 ρ r_e)` of the cloud
/// water, scaled by the inhomogeneity: no cloud reflects nothing, a cloud
/// with more water or smaller drops reflects more, and a cloud of the same
/// water at half the cover has the same in-cloud optical depth.
#[test]
fn the_cloud_reflectance_follows_the_cloud_water() {
    let phys = Physics::earth();
    assert_eq!(phys.cloud_water, 0.11);
    assert_eq!(phys.cloud_radius, 14.0);
    assert_eq!(phys.cloud_inhomogeneity, 0.7);
    let (p_half, t, q) = thick_column(25.0);
    let n = t.len();
    let low = n - 1;
    let none = vec![0.0; n];
    assert_eq!(
        radiation::cloud_reflectance(&phys, &p_half, &q, &t, &none, 0.0),
        0.0
    );
    let mut cloud = vec![0.0; n];
    cloud[low] = 1.0;
    let mut cwp = vec![0.0; n];
    radiation::cloud_water(&phys, &p_half, &q, &t, &cloud, &mut cwp);
    let tau = 1.5 * cwp[low] / 14.0;
    let x = 0.75 * 0.15 * 0.7 * tau;
    let r = radiation::cloud_reflectance(&phys, &p_half, &q, &t, &cloud, 1.0);
    assert!((r - x / (1.0 + x)).abs() < 1e-12, "{r} {}", x / (1.0 + x));
    // Half the cover: the same in-cloud depth.
    cloud[low] = 0.5;
    let half = radiation::cloud_reflectance(&phys, &p_half, &q, &t, &cloud, 0.5);
    assert!((half - r).abs() < 1e-12, "{half} {r}");
    // Smaller drops and more water reflect more.
    cloud[low] = 1.0;
    let mut small = phys.clone();
    small.cloud_radius = 7.0;
    let wet = Physics {
        cloud_water: 0.21,
        ..phys.clone()
    };
    let r_small = radiation::cloud_reflectance(&small, &p_half, &q, &t, &cloud, 1.0);
    let r_wet = radiation::cloud_reflectance(&wet, &p_half, &q, &t, &cloud, 1.0);
    assert!(r_small > r && r_wet > r, "{r} {r_small} {r_wet}");
    // The water of the column below the cover: a thin high ice cloud
    // reflects less than the low cloud.
    let mut high = vec![0.0; n];
    high[HIGH] = 1.0;
    let r_high = radiation::cloud_reflectance(&phys, &p_half, &q, &t, &high, 1.0);
    assert!(r_high > 0.0 && r_high < r, "{r_high} {r}");
    eprintln!("R: low {r:.3} high {r_high:.3} small drops {r_small:.3} ccm3 water {r_wet:.3}");
}

/// The shortwave of the air reflects the cloud reflectance times the cover.
#[test]
fn the_shortwave_reflects_with_the_cloud_water() {
    let phys = Physics::earth();
    let (p_half, _, t, q) = earth_column(0.7, 288.0);
    let mut cloud = vec![0.0; 16];
    cloud[13] = 0.5;
    let cover = clouds::total_cover(&cloud);
    let r_cl = radiation::cloud_reflectance(&phys, &p_half, &q, &t, &cloud, cover);
    let mut heat = vec![0.0; 16];
    let zero = vec![0.0; 16];
    let s = [600.0, 400.0];
    let clear = radiation::shortwave(&phys, &p_half, &q, &t, &zero, 0.0, s, 0.5, &mut heat);
    let cloudy = radiation::shortwave(&phys, &p_half, &q, &t, &cloud, cover, s, 0.5, &mut heat);
    for b in 0..2 {
        // The reflected beam of the cloud loses a little to the air above it.
        let gain = cloudy.reflectance[b] - clear.reflectance[b];
        assert!(
            gain > 0.8 * r_cl * cover && gain < r_cl * cover,
            "{b} {gain} {r_cl}"
        );
    }
}

/// The ice share and the ice radius of CCM3.
#[test]
fn the_ice_share_and_radius_follow_ccm3() {
    assert_eq!(radiation::ice_share(273.15), 0.0);
    assert!((radiation::ice_share(263.15 - 10.0) - 0.5).abs() < 1e-12);
    assert_eq!(radiation::ice_share(230.0), 1.0);
    assert_eq!(radiation::ice_radius(0.9), 10.0);
    assert!((radiation::ice_radius(0.0) - 30.0).abs() < 1e-12);
}

#[test]
fn the_shortwave_budget_closes() {
    let phys = Physics::earth();
    let (p_half, _, t, q) = earth_column(0.7, 288.0);
    let cloud: Vec<f64> = (0..16).map(|k| if k > 8 { 0.4 } else { 0.0 }).collect();
    let cover = clouds::total_cover(&cloud);
    let s = [600.0, 400.0];
    let mut heat = vec![0.0; 16];
    let out = radiation::shortwave(&phys, &p_half, &q, &t, &cloud, cover, s, 0.5, &mut heat);
    // The heating of the levels is the light that the air absorbs.
    let sum: f64 = (0..16)
        .map(|k| heat[k] * CP * mass(&phys, &p_half, k))
        .sum();
    assert!((sum - out.air).abs() < 1e-9 * out.air, "{sum} {}", out.air);
    for b in 0..2 {
        let a = s[b] * (1.0 - out.reflectance[b]) - out.down_surface[b];
        assert!(a > 0.0, "the air absorbs");
    }
    assert!(heat.iter().all(|&h| h >= 0.0));
}

#[test]
fn the_betts_miller_scheme_conserves_enthalpy_and_balances_the_precipitations() {
    let phys = Physics::earth();
    let (p_half, p_full, mut t, mut q, mut scratch) = convecting_column(&phys);
    let (t0, q0) = (t.clone(), q.clone());
    let before = moist_enthalpy(&phys, &p_half, &t, &q);
    let out = convection::sbm(
        &phys,
        &p_half,
        &p_full,
        &mut t,
        &mut q,
        1800.0,
        &mut scratch,
    );
    assert!(out.top.is_some() && !out.shallow, "{out:?}");
    assert!(out.rain > 0.0);
    let after = moist_enthalpy(&phys, &p_half, &t, &q);
    assert!(
        (after - before).abs() < 1e-12 * before,
        "{}",
        (after - before) / before
    );
    let p_t: f64 = (0..16)
        .map(|k| CP / phys.lv * (t[k] - t0[k]) * mass(&phys, &p_half, k))
        .sum();
    let p_q: f64 = (0..16)
        .map(|k| -(q[k] - q0[k]) * mass(&phys, &p_half, k))
        .sum();
    assert!((p_t - p_q).abs() < 1e-12 * p_q, "{p_t} {p_q}");
    assert!((out.rain - p_q).abs() < 1e-12 * p_q);
    assert!(q.iter().all(|&x| x >= 0.0));
}

#[test]
fn the_betts_miller_scheme_relaxes_to_the_reference_profile_of_frierson() {
    // Frierson (2007): RH_ref = 0.8, in the range of the paper, and τ = 2 h.
    // With Δt = τ the column reaches q_ref = 0.8 q_s(T_ref) and T_ref plus
    // one constant shift.
    let phys = Physics::earth();
    assert_eq!(phys.rh_sbm, 0.8);
    assert_eq!(phys.tau_sbm, 7200.0);
    let (p_half, p_full, mut t, mut q, mut scratch) = convecting_column(&phys);
    let out = convection::sbm(
        &phys,
        &p_half,
        &p_full,
        &mut t,
        &mut q,
        7200.0,
        &mut scratch,
    );
    let top = out.top.expect("convects");
    assert!(!out.shallow);
    let shift = t[15] - scratch.t_ref[15];
    for k in top..16 {
        assert!((t[k] - scratch.t_ref[k] - shift).abs() < 1e-9, "{k}");
        let want = 0.8 * saturation(scratch.t_ref[k], p_full[k]).0;
        assert!((q[k] - want).abs() < 1e-12 * want.max(1e-9), "{k}");
    }
    // The parcel is dry below its lifting condensation level, and the
    // pseudo-adiabat is warmer than the dry adiabat above it.
    assert!(out.base < 15);
    let dry =
        |k: usize| (CP * 0.0 + (CP * scratch.t_ref[15] + scratch.phi[15] - scratch.phi[k])) / CP;
    assert!(scratch.t_ref[out.base] >= dry(out.base) - 1e-9);
    // A stable column does not convect.
    let (p_half, p_full, mut t, mut q) = earth_column(0.5, 288.0);
    for (k, x) in t.iter_mut().enumerate() {
        *x = 230.0 + 4.0 * k as f64;
    }
    let mut scratch = scratch_for(&p_half, &t, 0.0);
    let out = convection::sbm(
        &phys,
        &p_half,
        &p_full,
        &mut t,
        &mut q,
        7200.0,
        &mut scratch,
    );
    assert!(out.top.is_none() && out.rain == 0.0);
}

#[test]
fn condensation_conserves_enthalpy_and_ends_saturated_at_most() {
    let phys = Physics::earth();
    let (p_half, p_full, mut t, mut q) = earth_column(1.0, 295.0);
    for k in 0..16 {
        q[k] *= 1.0 + 0.4 * (k % 3) as f64;
    }
    let before = moist_enthalpy(&phys, &p_half, &t, &q);
    let w0: f64 = (0..16).map(|k| q[k] * mass(&phys, &p_half, k)).sum();
    let rain = condensation::condense(&phys, &p_half, &p_full, &mut t, &mut q);
    let after = moist_enthalpy(&phys, &p_half, &t, &q);
    assert!(rain > 0.0);
    assert!((after - before).abs() < 1e-12 * before);
    let w1: f64 = (0..16).map(|k| q[k] * mass(&phys, &p_half, k)).sum();
    assert!((w0 - w1 - rain).abs() < 1e-12 * w0);
    for k in 0..16 {
        let rh = q[k] / saturation(t[k], p_full[k]).0;
        assert!(rh <= 1.0 + 1e-9, "{k}: {rh}");
    }
}

#[test]
fn the_saturation_humidity_follows_clausius_clapeyron() {
    // Bolton (1980) at 15 °C: e_s = 1705 Pa; the slope is L_v/(R_v T²) per K.
    let (q, dq) = saturation(288.15, 101_325.0);
    assert!((q - 0.622 * 1705.0 / 101_325.0).abs() < 0.01 * q, "{q}");
    let cc = 2.5e6 / (461.5 * 288.15 * 288.15);
    assert!((dq / q - cc).abs() < 0.08 * cc, "{}", dq / q);
}

#[test]
fn the_drag_decreases_with_the_richardson_number_and_keeps_a_long_tail() {
    let phys = Physics::earth();
    let (z_a, z0) = (250.0_f64, 3.21e-5_f64);
    let neutral = (0.4 / (z_a / z0).ln()).powi(2);
    let c = |ri: f64| boundary::drag_coefficients(&phys, z_a, z0, ri);
    assert!((c(0.0)[0] - neutral).abs() < 1e-15 && (c(0.0)[1] - neutral).abs() < 1e-15);
    assert_eq!(c(-5.0), [neutral; 2]);
    let mut last = [neutral; 2];
    for i in 1..400 {
        let ri = i as f64 / 100.0;
        let now = c(ri);
        assert!(now[0] < last[0] && now[1] < last[1], "{ri}");
        // Heat mixes less than momentum in stable air, and neither stops.
        assert!(now[1] < now[0] && now[1] > 0.0, "{ri}");
        last = now;
    }
    // The values of Viterbo et al. (1999) with b = 5 and d = 1.
    let f = |ri: f64| c(ri).map(|x| x / neutral);
    assert!((f(1.0)[1] - 1.0 / (1.0 + 10.0 * 2f64.sqrt())).abs() < 1e-12);
    assert!((f(1.0)[0] - 1.0 / (1.0 + 10.0 / 2f64.sqrt())).abs() < 1e-12);
    // A rougher surface drags more.
    assert!(boundary::drag_coefficients(&phys, z_a, 0.1, 0.0)[0] > neutral);
    // Neutral drag over the sea is of the order of 1e-3 (Frierson et al. 2006).
    assert!(neutral > 5e-4 && neutral < 2e-3, "{neutral}");
}

/// Three tiles of a column of the Earth.
fn tiles() -> [Tile; TILES] {
    [
        Tile {
            share: 0.3,
            t_s: 302.0,
            wetness: 0.4,
            z0: 0.3,
            albedo: [0.1, 0.3],
            capacity: 4.2e6,
            conductance: 0.0,
            t_deep: 302.0,
        },
        Tile {
            share: 0.5,
            t_s: 297.0,
            wetness: 1.0,
            z0: 3.21e-5,
            albedo: [0.06, 0.06],
            capacity: 2.0e8,
            conductance: 0.0,
            t_deep: 297.0,
        },
        Tile {
            share: 0.2,
            t_s: 262.0,
            wetness: 1.0,
            z0: 1e-3,
            albedo: [0.7, 0.3],
            capacity: 0.0,
            conductance: 2.0,
            t_deep: 271.35,
        },
    ]
}

fn winds() -> (Vec<f64>, Vec<f64>) {
    let u = (0..16).map(|k| 2.0 + 0.9 * k as f64).collect();
    let v = (0..16).map(|k| -1.0 + 0.2 * k as f64).collect();
    (u, v)
}

#[test]
fn the_boundary_layer_conserves_heat_water_and_momentum_with_the_surface_fluxes() {
    for oro_sd in [0.0_f64, 80.0] {
        let phys = Physics::earth();
        let (p_half, p_full, mut t, mut q) = earth_column(0.7, 290.0);
        let (mut u, mut v) = winds();
        let phi_s = 500.0 * phys.g;
        let mut scratch = scratch_for(&p_half, &t, phi_s);
        let mut tl = tiles();
        let (t0, q0, u0, v0) = (t.clone(), q.clone(), u.clone(), v.clone());
        let tiles0 = tl;
        let dt = 1200.0;
        let sw = [250.0, 180.0, 60.0];
        let x = BoundaryIn {
            p_half: &p_half,
            p_full: &p_full,
            phi_s,
            lw_down: 330.0,
            sw_absorbed: sw,
            oro_a1: boundary::tofd_a1_from_sd(oro_sd),
            dt,
        };
        let out = boundary::solve(
            &phys,
            &x,
            &mut t,
            &mut q,
            &mut u,
            &mut v,
            &mut tl,
            &mut scratch,
        );
        let (mut ds, mut dq, mut du, mut dv) = (0.0, 0.0, 0.0, 0.0);
        for k in 0..16 {
            let m = mass(&phys, &p_half, k);
            ds += m * CP * (t[k] - t0[k]) / dt;
            dq += m * (q[k] - q0[k]) / dt;
            du += m * (u[k] - u0[k]) / dt;
            dv += m * (v[k] - v0[k]) / dt;
        }
        let (mut h, mut e) = (0.0, 0.0);
        for i in 0..TILES {
            h += tl[i].share * out.tiles[i].sensible;
            e += tl[i].share * out.tiles[i].evaporation;
            // The energy balance of each tile closes.
            let f = &out.tiles[i];
            let sum = sw[i] + f.lw_net - f.sensible - f.latent + f.conduction;
            let change = tiles0[i].capacity * f.delta_t / dt;
            assert!(
                (sum - change).abs() < 1e-8 * (1.0 + sum.abs()),
                "tile {i}: {sum} {change}"
            );
            assert!((tl[i].t_s - tiles0[i].t_s - f.delta_t).abs() < 1e-12);
        }
        let h = h + out.ke_heating;
        assert!((ds - h).abs() < 1e-10 * ds.abs().max(h.abs()), "{ds} {h}");
        assert!((dq - e).abs() < 1e-10 * e.abs(), "{dq} {e}");
        let (tx, ty) = (
            out.stress[0] + out.oro_stress[0],
            out.stress[1] + out.oro_stress[1],
        );
        assert!((du + tx).abs() < 1e-10 * tx.abs(), "{du} {tx}");
        assert!((dv + ty).abs() < 1e-10 * ty.abs(), "{dv} {ty}");
        if oro_sd > 0.0 {
            assert!(out.oro_stress[0] > 0.0);
        } else {
            assert_eq!(out.oro_stress, [0.0, 0.0]);
        }
        // The drag slows the wind, and the warm surface heats and wets the air.
        assert!(u[15] < u0[15] && t[15] != t0[15] && q[15] > q0[15]);
        assert!(out.height > out.z_a && out.ke_heating > 0.0);
        assert!(q.iter().all(|&x| x >= 0.0));
    }
}

#[test]
fn a_stable_column_has_no_mixing_above_the_surface_layer() {
    let phys = Physics::earth();
    let (p_half, p_full, mut t, mut q) = earth_column(0.5, 285.0);
    let (mut u, mut v) = winds();
    let mut scratch = scratch_for(&p_half, &t, 0.0);
    let mut tl = tiles();
    for tile in &mut tl {
        tile.t_s = t[15] - 12.0;
    }
    let (t0, u0) = (t.clone(), u.clone());
    let x = BoundaryIn {
        p_half: &p_half,
        p_full: &p_full,
        phi_s: 0.0,
        lw_down: 300.0,
        sw_absorbed: [0.0; 3],
        oro_a1: 0.0,
        dt: 1200.0,
    };
    let out = boundary::solve(
        &phys,
        &x,
        &mut t,
        &mut q,
        &mut u,
        &mut v,
        &mut tl,
        &mut scratch,
    );
    // The surface cools the lowest levels at most; the top is untouched.
    assert!(out.tiles.iter().all(|f| f.sensible <= 1e-9));
    assert!((u[2] - u0[2]).abs() < 1e-12 && (t[2] - t0[2]).abs() < 1e-12);
}

#[test]
fn the_cloud_overlap_is_maximum_in_a_group_and_random_between_groups() {
    assert!((clouds::total_cover(&[0.0, 0.3, 0.5, 0.2, 0.0]) - 0.5).abs() < 1e-15);
    assert!((clouds::total_cover(&[0.3, 0.0, 0.4]) - (1.0 - 0.7 * 0.6)).abs() < 1e-15);
    assert!(
        (clouds::total_cover(&[0.2, 0.0, 0.5, 0.0, 0.5]) - (1.0 - 0.8 * 0.5 * 0.5)).abs() < 1e-15
    );
    assert_eq!(clouds::total_cover(&[0.0; 5]), 0.0);
    // A group with a smaller fraction in its middle: the cloud under it
    // overlaps the upper one only in part.
    let c = 1.0 - 0.44 * (1.0 - 0.45) / (1.0 - 0.29);
    assert!((clouds::total_cover(&[0.56, 0.29, 0.45]) - c).abs() < 1e-15);
    assert_eq!(clouds::total_cover(&[1.0, 0.2]), 1.0);
}

#[test]
fn the_layer_cloud_follows_slingo_and_klein_and_hartmann() {
    let phys = Physics::earth();
    // The critical humidity of CCM3.
    assert_eq!(phys.rh_crit, 0.9);
    let (_, p_full, t, mut q) = earth_column(1.0, 288.0);
    for k in 0..16 {
        q[k] = 0.95 * saturation(t[k], p_full[k]).0;
    }
    let mut cloud = vec![0.0; 16];
    let mut x = CloudIn {
        p_full: &p_full,
        t: &t,
        q: &q,
        p_s: 101_325.0,
        conv_rain: 0.0,
        conv_base: 15,
        conv_top: None,
        water_share: 0.0,
    };
    clouds::layer_clouds(&phys, &x, &mut cloud);
    // (0.95 − 0.9) / (1 − 0.9) = 0.5, squared, in the troposphere. The
    // isothermal air above 181 hPa has no layer cloud.
    let first = clouds::first_tropospheric_level(&x);
    assert_eq!(first, 5, "{cloud:?}");
    assert!(cloud[..first].iter().all(|&c| c == 0.0), "{cloud:?}");
    assert!(
        cloud[first..].iter().all(|&c| (c - 0.25).abs() < 1e-12),
        "{cloud:?}"
    );
    // The convective cloud of 10 mm/day: 0.245 + 0.125 ln 10.
    x.conv_rain = 10.0 / 86_400.0;
    x.conv_top = Some(5);
    clouds::layer_clouds(&phys, &x, &mut cloud);
    let want = 0.245 + 0.125 * 10.0_f64.ln();
    assert!((cloud[10] - want).abs() < 1e-12 && (cloud[5] - want).abs() < 1e-12);
    assert_eq!(cloud[3], 0.0);
    // The stratus over water: 0.057 LTS − 0.5573 in one level.
    x.conv_top = None;
    x.conv_rain = 0.0;
    let q_dry: Vec<f64> = (0..16)
        .map(|k| 0.1 * saturation(t[k], p_full[k]).0)
        .collect();
    let x = CloudIn {
        q: &q_dry,
        water_share: 1.0,
        ..x
    };
    clouds::layer_clouds(&phys, &x, &mut cloud);
    let n = cloud.iter().filter(|&&c| c > 0.0).count();
    assert!(n <= 1);
    assert!(cloud.iter().all(|&c| (0.0..=1.0).contains(&c)));
}

#[test]
fn the_turbulent_orographic_drag_grows_with_the_terrain_and_fades_with_height() {
    let phys = Physics::earth();
    let a = boundary::tofd_amplitude(boundary::tofd_a1_from_sd(50.0));
    assert!(a > 1e-3 && a < 1e-2, "{a}");
    assert!((boundary::tofd_amplitude(boundary::tofd_a1_from_sd(100.0)) / a - 4.0).abs() < 1e-12);
    let c = |z| boundary::tofd_coefficient(&phys, a, z);
    assert!(c(50.0) > c(200.0) && c(200.0) > c(1000.0));
    assert!(c(8000.0) < 1e-3 * c(100.0));
}

#[test]
fn a_full_column_step_closes_the_energy_and_light_budgets() {
    let phys = Physics::earth();
    let (p_half, p_full, mut t, mut q) = earth_column(0.8, 296.0);
    let (mut u, mut v) = winds();
    let mut tl = tiles();
    let mut cache = Cache::new(16);
    let mut scratch = Scratch::new(16);
    let mut out = ColumnOut::default();
    let dt = 1200.0;
    let s = [550.0, 380.0];
    let mut since = 0.0;
    for step in 0..30 {
        let (t0, q0) = (t.clone(), q.clone());
        let e0 = moist_enthalpy(&phys, &p_half, &t0, &q0);
        let ke = |u: &[f64], v: &[f64]| -> f64 {
            (0..16)
                .map(|k| 0.5 * mass(&phys, &p_half, k) * (u[k] * u[k] + v[k] * v[k]))
                .sum()
        };
        let ke0 = ke(&u, &v);
        let tiles_before = tl;
        let x = ColumnIn {
            phys: &phys,
            p_half: &p_half,
            p_full: &p_full,
            phi_s: 0.0,
            oro_a1: boundary::tofd_a1_from_sd(30.0),
            insolation: s,
            dry_tau: 0.276,
            dt,
            update_radiation: step % 6 == 0,
        };
        let mut st = ColumnState {
            t: &mut t,
            q: &mut q,
            u: &mut u,
            v: &mut v,
            tiles: &mut tl,
        };
        step_column(&x, &mut st, &mut cache, &mut scratch, &mut out);
        let e1 = moist_enthalpy(&phys, &p_half, &t, &q);
        let b = &out.boundary;
        // The air and the surface together: the light that they absorb, minus
        // the outgoing longwave, minus the longwave that the held radiation
        // left out, plus the conduction. The kinetic energy counts as energy.
        let air = (e1 - e0 + ke(&u, &v) - ke0) / dt;
        let ground: f64 = (0..TILES)
            .map(|i| tiles_before[i].share * tiles_before[i].capacity * b.tiles[i].delta_t / dt)
            .sum();
        let conduction: f64 = (0..TILES)
            .map(|i| tl[i].share * b.tiles[i].conduction)
            .sum();
        let sw_ground: f64 = (0..TILES)
            .map(|i| {
                let mut a = 0.0;
                for band in 0..2 {
                    let (al, r) = (tiles_before[i].albedo[band], out.reflectance[band]);
                    a += out.sw_down[band] * (1.0 - al) / (1.0 - al * r);
                }
                tiles_before[i].share * a
            })
            .sum();
        let want = out.sw_air + sw_ground - out.olr - out.lw_mismatch + conduction;
        assert!(
            (air + ground - want).abs() < 1e-8 * (want.abs() + 1.0),
            "step {step}: {} {want}",
            air + ground
        );
        assert!(b.ke_heating > 0.0);
        // The mismatch of the held longwave adds up between the updates.
        if step % 6 == 0 {
            since = 0.0;
        }
        since += out.lw_mismatch * dt;
        assert!((out.lw_mismatch_since_update - since).abs() < 1e-9 * (since.abs() + 1.0));
        // The light at the top is absorbed by the air and the tiles, or leaves.
        let absorbed: f64 = (0..TILES)
            .map(|i| {
                let mut a = 0.0;
                for band in 0..2 {
                    let (al, r) = (tiles_before[i].albedo[band], out.reflectance[band]);
                    a += out.sw_down[band] * (1.0 - al) / (1.0 - al * r);
                }
                tiles_before[i].share * a
            })
            .sum();
        let total = s[0] + s[1];
        assert!(
            (total - out.sw_air - absorbed - out.sw_reflected).abs() < 1e-9 * total,
            "step {step}"
        );
        assert!(out.precip_convective >= 0.0 && out.precip_large_scale >= 0.0);
        assert!(
            t.iter().all(|x| x.is_finite() && *x > 150.0 && *x < 400.0),
            "step {step}: {t:?}"
        );
        assert!(q.iter().all(|&x| (0.0..0.1).contains(&x)));
    }
    assert!((0.0..=1.0).contains(&out.cloud_cover));
    assert!(out.olr > 100.0 && out.olr < 400.0, "{}", out.olr);
    assert!((2.0..=9.8).contains(&out.lapse_k_per_km));
}

#[test]
fn the_parcel_converges_at_any_pressure_and_temperature() {
    // The old solve (three iterations from the dry adiabat) was 26 K off at
    // 324 hPa for a 320 K surface at 1 bar.
    let phys = Physics::earth();
    for ps in [1.0e4, 1.0e5, 1.0e6] {
        for ts in [280.0, 300.0, 320.0, 340.0] {
            let (p_half, p_full) = levels(&ETA16, ps);
            let t: Vec<f64> = p_full
                .iter()
                .map(|p| (ts * (p / ps).powf(0.19)).max(215.0))
                .collect();
            let mut q: Vec<f64> = t
                .iter()
                .zip(&p_full)
                .map(|(&t, &p)| 0.3 * saturation(t, p).0)
                .collect();
            q[15] = 0.8 * saturation(t[15], p_full[15]).0;
            let s = scratch_for(&p_half, &t, 0.0);
            let (mut a, mut b, mut qp) = (vec![0.0; 16], vec![0.0; 16], vec![0.0; 16]);
            convection::parcel(&phys, &p_full, &s.phi, &t, &q, &mut a, &mut qp);
            convection::parcel_with(&phys, &p_full, &s.phi, &t, &q, &mut b, &mut qp, 60);
            let h0 = CP * t[15] + s.phi[15] + phys.lv * q[15];
            for k in 0..16 {
                assert!((a[k] - b[k]).abs() < 0.01, "ps {ps} ts {ts} level {k}");
                if qp[k] > q[15] {
                    let f = CP * a[k] + phys.lv * saturation(a[k], p_full[k]).0 + s.phi[k] - h0;
                    assert!(f.abs() < 1e-3 * CP, "ps {ps} ts {ts} level {k}: {f}");
                }
                assert!(a[k] < 2.0 * ts, "ps {ps} ts {ts} level {k}: {}", a[k]);
            }
        }
    }
}

#[test]
fn the_saturation_humidity_is_exact_and_capped() {
    // q_s = ε e_s / (p − (1 − ε) e_s) and its slope by finite difference.
    let (t, p) = (300.0_f64, 2.0e4_f64);
    let es = 611.2 * (17.67 * (t - 273.15) / (t - 29.65)).exp();
    let (q, dq) = saturation(t, p);
    assert!((q - 0.622 * es / (p - 0.378 * es)).abs() < 1e-14);
    let h = 1e-3;
    let fd = (saturation(t + h, p).0 - saturation(t - h, p).0) / (2.0 * h);
    assert!((dq - fd).abs() < 1e-6 * dq, "{dq} {fd}");
    // Where e_s reaches p, the humidity is 1 and the slope 0.
    let (q, dq) = saturation(400.0, 1.0e4);
    assert_eq!((q, dq), (1.0, 0.0));
    // The cap also holds where e_s < p but q_s > 1.
    let (q, dq) = saturation(340.0, 3.0e4);
    assert!(q <= 1.0 && (q < 1.0 || dq == 0.0));
}

#[test]
fn an_inversion_under_the_cloud_gives_no_convection() {
    // CAPE aloft, but the warm layer above the ground makes P_T < 0 (the
    // CAPE + CIN of Frierson 2007 is negative).
    let phys = Physics::earth();
    let (p_half, p_full, mut t, mut q, _) = convecting_with(&phys, 302.0, 0.9, 1.0);
    let mut s = scratch_for(&p_half, &t, 0.0);
    let clear = convection::sbm(
        &phys,
        &p_half,
        &p_full,
        &mut t.clone(),
        &mut q.clone(),
        1800.0,
        &mut s,
    );
    assert!(clear.rain > 0.0 && !clear.shallow, "{clear:?}");
    t[13] += 12.0;
    t[14] += 12.0;
    let mut s = scratch_for(&p_half, &t, 0.0);
    let (t0, q0) = (t.clone(), q.clone());
    let out = convection::sbm(&phys, &p_half, &p_full, &mut t, &mut q, 1800.0, &mut s);
    assert!(out.rain == 0.0 && out.top.is_none(), "{out:?}");
    assert_eq!((t, q), (t0, q0));
}

#[test]
fn the_qref_shallow_scheme_keeps_q_positive_and_conserves_water_and_enthalpy() {
    // A 320 K surface and a dry column: the reference is wetter than the air
    // (P_q < 0) while the parcel is buoyant (P_T > 0).
    let phys = Physics::earth();
    let (p_half, p_full, mut t, mut q, mut s) = convecting_with(&phys, 320.0, 0.2, 1.0);
    let (e0, w0) = (
        moist_enthalpy(&phys, &p_half, &t, &q),
        (0..16).map(|k| q[k] * mass(&phys, &p_half, k)).sum::<f64>(),
    );
    let out = convection::sbm(&phys, &p_half, &p_full, &mut t, &mut q, 1800.0, &mut s);
    assert!(
        out.shallow && out.top.is_some() && out.rain == 0.0,
        "{out:?}"
    );
    let w1: f64 = (0..16).map(|k| q[k] * mass(&phys, &p_half, k)).sum();
    assert!((w1 - w0).abs() < 1e-12 * w0);
    let e1 = moist_enthalpy(&phys, &p_half, &t, &q);
    assert!(
        (e1 - e0).abs() < 1e-12 * e0,
        "{} {} {out:?} {t:?} {q:?}",
        e1 - e0,
        e0
    );
    assert!(q.iter().all(|&x| x >= 0.0));
}

#[test]
fn the_diffusivity_follows_the_profile_of_frierson_et_al_2006() {
    let phys = Physics::earth();
    let (u_star, h, z0) = (0.3, 1500.0, 1e-3_f64);
    let kappa = phys.kappa_vk;
    // Neutral: K = κ u* z below f_b h (Eq. 17).
    let z = 100.0;
    let k = boundary::diffusivity(&phys, u_star, -0.5, z0.ln(), h, z);
    assert!((k - kappa * u_star * z).abs() < 1e-12);
    // Above: K_b(f_b h) (z / (f_b h)) [1 − (z − f_b h)/((1 − f_b) h)]² (Eq. 18).
    let zb = phys.f_b * h;
    for z in [200.0, 600.0, 1200.0, 1499.0] {
        let r = 1.0 - (z - zb) / ((1.0 - phys.f_b) * h);
        let want = kappa * u_star * zb * (z / zb) * r * r;
        let got = boundary::diffusivity(&phys, u_star, 0.0, z0.ln(), h, z);
        assert!((got - want).abs() < 1e-12 * want, "{z}");
    }
    assert_eq!(
        boundary::diffusivity(&phys, u_star, 0.0, z0.ln(), h, h),
        0.0
    );
    // Stable: K_b = κ u* z / [1 + (Ri/Ri_c) ln(z/z_0) / (1 − Ri/Ri_c)] (Eq. 20).
    let ri = 0.4 * phys.ri_c;
    let z = 80.0;
    let want = kappa * u_star * z / (1.0 + 0.4 * (z / z0).ln() / 0.6);
    let got = boundary::diffusivity(&phys, u_star, ri, z0.ln(), h, z);
    assert!((got - want).abs() < 1e-12 * want, "{got} {want}");
    // The stable profile also feeds Eq. 18 at f_b h.
    let z = 400.0;
    let r = 1.0 - (z - zb) / ((1.0 - phys.f_b) * h);
    let kb = kappa * u_star * zb / (1.0 + 0.4 * (zb / z0).ln() / 0.6);
    let got = boundary::diffusivity(&phys, u_star, ri, z0.ln(), h, z);
    assert!((got - kb * (z / zb) * r * r).abs() < 1e-12 * got);
    assert_eq!(
        boundary::diffusivity(&phys, u_star, 1.0, z0.ln(), h, 50.0),
        0.0
    );
}

#[test]
fn the_boundary_layer_height_is_measured_from_the_lowest_level() {
    // A neutral layer under an inversion: the height is at the inversion,
    // whatever the temperature of the ground.
    let phys = Physics::earth();
    let (p_half, p_full, t0, q0) = earth_column(0.5, 290.0);
    let s = scratch_for(&p_half, &t0, 0.0);
    let s_a = CP * t0[15] + s.phi[15];
    let mut t: Vec<f64> = (0..16).map(|k| (s_a - s.phi[k]) / CP).collect();
    for x in t.iter_mut().take(11) {
        *x += 30.0;
    }
    let mut heights = Vec::new();
    for t_s in [290.0, 320.0] {
        let mut s = scratch_for(&p_half, &t, 0.0);
        let (mut tt, mut q) = (t.clone(), q0.clone());
        let (mut u, mut v) = (vec![2.0; 16], vec![0.0; 16]);
        let mut tl = tiles();
        for tile in &mut tl {
            tile.t_s = t_s;
        }
        let x = BoundaryIn {
            p_half: &p_half,
            p_full: &p_full,
            phi_s: 0.0,
            lw_down: 300.0,
            sw_absorbed: [0.0; 3],
            oro_a1: 0.0,
            dt: 600.0,
        };
        let out = boundary::solve(&phys, &x, &mut tt, &mut q, &mut u, &mut v, &mut tl, &mut s);
        heights.push((out.height, (s.phi[11] / phys.g, s.phi[10] / phys.g)));
    }
    assert!((heights[0].0 - heights[1].0).abs() < 1e-9, "{heights:?}");
    let (z_lo, z_hi) = heights[0].1;
    assert!(
        heights[0].0 > z_lo - 1.0 && heights[0].0 < z_hi,
        "{heights:?}"
    );
}

#[test]
fn the_terrain_spectrum_gives_the_amplitude_from_a_structure_function() {
    // σ_flt² = a1 I_H k_flt^n1 (Beljaars et al. 2004).
    let a1 = boundary::tofd_a1_from_sd(50.0);
    assert!((boundary::tofd_filtered_variance(a1) - 2500.0).abs() < 1e-9);
    // The two branches meet at k_1.
    let (n1, n2) = (boundary::TOFD_N1, boundary::TOFD_N2);
    let k1 = boundary::TOFD_K1;
    assert!((k1.powf(n1) - k1.powf(n1 - n2) * k1.powf(n2)).abs() < 1e-9 * k1.powf(n1));
    // J = −Γ(n1 + 1) cos(π (n1 + 1) / 2) with Γ(−0.9) = Γ(0.1) / −0.9 and
    // Γ(0.1) = 9.513507699.
    let j = boundary::tofd_power_law_integral();
    let closed = 9.513_507_699 / 0.9 * (0.45 * std::f64::consts::PI).cos();
    assert!((j / closed - 1.0).abs() < 1e-6, "{j} {closed}");
    // At a lag far above 1/k_1 the spectrum is the pure power law, so G
    // approaches 2 J Δ^(−1−n1); the steeper branch above k_1 adds a
    // deficit that falls as (k_1 Δ)^(n1 + 1).
    let mut previous = f64::INFINITY;
    for delta in [3.0e5, 3.0e6, 3.0e7] {
        let g = boundary::tofd_structure(delta);
        let power = 2.0 * j * delta.powf(-1.0 - n1);
        let error = (g / power - 1.0).abs();
        eprintln!("G({delta:e}) = {g:.4e}, power law {power:.4e}, error {error:.4}");
        assert!(error < 0.05 && error < previous, "{delta} {error}");
        previous = error;
    }
    // The quadrature has converged: a lag at the Earth texel gives the same
    // value from the structure function of a spectrum at twice the lag only
    // through the scaling of each branch.
    let delta = 9.0e3;
    let g = boundary::tofd_structure(delta);
    assert!(g > 0.0 && g.is_finite());
    let g_fine = boundary::tofd_structure(delta * (1.0 + 1e-9));
    assert!((g_fine / g - 1.0).abs() < 1e-6);
    let a = boundary::tofd_a1_from_difference(2.0 * g, delta);
    assert!((a - 2.0).abs() < 1e-12);
    assert_eq!(boundary::tofd_a1_from_difference(-1.0, delta), 0.0);
    eprintln!("J = {j:.6}, G(9 km) = {g:.4e} m²");
}

/// The mean of `oro_a1` of an atmosphere with a terrain of the face size
/// `size` that `height` gives at the texel, in m, over a model grid of 16.
fn a1_of_terrain(size: usize, height: impl Fn(usize, usize, usize) -> f64) -> f64 {
    use isotherm_sim::Setup;
    use isotherm_sim::model::Params;
    let mut world = isotherm_world::World::flat("t", isotherm_world::Planet::earth(), size);
    world.terrain.sea_level_m = -1000.0;
    for face in 0..6 {
        for y in 0..size {
            for x in 0..size {
                let level = world.terrain.level(height(face, x, y));
                world.terrain.heights.set(face, x, y, level);
            }
        }
    }
    let grid = isotherm_sim::Grid::new(16);
    let setup = Setup::new(&world, &grid, Params::earth());
    let config = isotherm_sim::atmos::Config {
        core_n: Some(16),
        ..Default::default()
    };
    let atm = isotherm_sim::atmos::Atmosphere::with_config(&grid, &setup, config);
    let a1 = atm.oro_a1();
    a1.iter().sum::<f64>() / a1.len() as f64
}

#[test]
fn a_plane_slope_gives_a_small_amplitude_and_rough_terrain_a_large_one() {
    // The texel of the Earth at 2048 per face is 4.5 km.
    let size = 2048;
    let texel = 6.371e6 * (2.0 * std::f64::consts::PI / 3.0_f64).sqrt() / size as f64;
    // A slope of 300 m per 300 km.
    let slope = a1_of_terrain(size, |_, x, _| 2000.0 + 300.0 / 3.0e5 * texel * x as f64);
    // Independent heights with an RMS texel difference of 300 m: the
    // difference of two heights of the standard deviation `sd` has an RMS of
    // `sd √2`.
    let sd = 300.0 / 2.0_f64.sqrt();
    let noise = |f: usize, x: usize, y: usize| {
        let mut h = ((f * size + y) * size + x) as u64 ^ 0x9E37_79B9_7F4A_7C15;
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^= h >> 31;
        (h >> 11) as f64 / (1u64 << 53) as f64 - 0.5
    };
    let rough = a1_of_terrain(size, |f, x, y| {
        3000.0 + noise(f, x, y) * sd * 12.0_f64.sqrt()
    });
    eprintln!("a1 of the slope {slope:.4}, a1 of the rough terrain {rough:.2}");
    assert!(slope < 0.2, "{slope}");
    assert!(rough > 10.0, "{rough}");
}

#[test]
fn the_amplitude_of_the_earth_changes_little_with_the_model_grid() {
    use isotherm_sim::Setup;
    use isotherm_sim::model::Params;
    let world = isotherm_import::earth().unwrap();
    let places = [
        ("Alps", 46.5_f64, 10.0_f64),
        ("Great Plains", 40.0, -100.0),
        ("Tibet", 33.0, 88.0),
    ];
    let mut means = Vec::new();
    for n in [64, 128, 256] {
        let grid = isotherm_sim::Grid::new(n);
        let setup = Setup::new(&world, &grid, Params::earth());
        let config = isotherm_sim::atmos::Config {
            core_n: Some(16),
            ..Default::default()
        };
        let atm = isotherm_sim::atmos::Atmosphere::with_config(&grid, &setup, config);
        let core = atm.core_grid();
        let ratio = atm.ratio();
        // The land share of each core cell.
        let mut land = vec![0.0; core.len()];
        for i in 0..grid.len() {
            let (f, x, y) = grid.face_xy(i);
            land[core.index(f, x / ratio, y / ratio)] += f64::from(u8::from(setup.land[i]));
        }
        let per = (ratio * ratio) as f64;
        let a1 = atm.oro_a1();
        let (mut sum, mut count) = (0.0, 0.0);
        for c in 0..core.len() {
            if land[c] / per >= 0.5 {
                sum += a1[c];
                count += 1.0;
            }
        }
        let mean = sum / count;
        let mut text = format!("n = {n}: land mean a1 = {mean:.3}");
        for (name, lat, lon) in places {
            let (lat, lon) = (lat.to_radians(), lon.to_radians());
            let p = [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()];
            let c = (0..core.len())
                .max_by(|&a, &b| {
                    isotherm_sim::grid::dot(core.center(a), p)
                        .total_cmp(&isotherm_sim::grid::dot(core.center(b), p))
                })
                .unwrap();
            let sigma = boundary::tofd_filtered_variance(a1[c]).sqrt();
            text += &format!("; {name} a1 = {:.2} (sigma_flt {sigma:.1} m)", a1[c]);
        }
        eprintln!("{text}");
        means.push(mean);
    }
    let (lo, hi) = means
        .iter()
        .fold((f64::MAX, 0.0_f64), |(l, h), &m| (l.min(m), h.max(m)));
    assert!(lo > 0.0 && hi / lo < 1.5, "{means:?}");
}

#[test]
fn the_radiation_clamps_negative_humidity() {
    let phys = Physics::earth();
    let (p_half, _, _, q) = earth_column(0.7, 288.0);
    let mut negative = q.clone();
    negative[3] = -1e-3;
    let mut clamped = q.clone();
    clamped[3] = 0.0;
    assert_eq!(
        radiation::column_water(&negative, &p_half, phys.g),
        radiation::column_water(&clamped, &p_half, phys.g)
    );
    let t = vec![250.0; 16];
    let (mut a, mut b) = (vec![0.0; 17], vec![0.0; 17]);
    let (mut aw, mut bw) = (vec![0.0; 17], vec![0.0; 17]);
    radiation::optical_depth(&phys, 0.3, &p_half, &negative, &t, &mut a, &mut aw);
    radiation::optical_depth(&phys, 0.3, &p_half, &clamped, &t, &mut b, &mut bw);
    assert_eq!((a, aw), (b, bw));
    let cloud = vec![0.0; 16];
    let (mut ha, mut hb) = (vec![0.0; 16], vec![0.0; 16]);
    let sa = radiation::shortwave(
        &phys,
        &p_half,
        &negative,
        &t,
        &cloud,
        0.0,
        [500.0, 300.0],
        0.5,
        &mut ha,
    );
    let sb = radiation::shortwave(
        &phys,
        &p_half,
        &clamped,
        &t,
        &cloud,
        0.0,
        [500.0, 300.0],
        0.5,
        &mut hb,
    );
    assert_eq!((sa, ha), (sb, hb));
}

#[test]
#[should_panic(expected = "at least two levels")]
fn a_column_needs_two_levels() {
    let phys = Physics::earth();
    let p_half = [0.0, 101_325.0];
    let p_full = [50_000.0];
    let (mut t, mut q, mut u, mut v) = ([280.0], [0.005], [3.0], [0.0]);
    let mut tl = tiles();
    let x = ColumnIn {
        phys: &phys,
        p_half: &p_half,
        p_full: &p_full,
        phi_s: 0.0,
        oro_a1: 0.0,
        insolation: [300.0, 200.0],
        dry_tau: 0.3,
        dt: 600.0,
        update_radiation: true,
    };
    let mut st = ColumnState {
        t: &mut t,
        q: &mut q,
        u: &mut u,
        v: &mut v,
        tiles: &mut tl,
    };
    step_column(
        &x,
        &mut st,
        &mut Cache::new(1),
        &mut Scratch::new(1),
        &mut ColumnOut::default(),
    );
}

#[test]
fn the_lapse_rate_is_positive_where_the_temperature_falls_with_height() {
    let phys = Physics::earth();
    let (p_half, p_full, mut t, mut q) = earth_column(0.5, 288.0);
    let (mut u, mut v) = winds();
    let mut tl = tiles();
    let mut cache = Cache::new(16);
    let mut scratch = Scratch::new(16);
    let mut out = ColumnOut::default();
    let x = ColumnIn {
        phys: &phys,
        p_half: &p_half,
        p_full: &p_full,
        phi_s: 0.0,
        oro_a1: boundary::tofd_a1_from_sd(30.0),
        insolation: [550.0, 380.0],
        dry_tau: 0.276,
        dt: 1200.0,
        update_radiation: true,
    };
    let mut st = ColumnState {
        t: &mut t,
        q: &mut q,
        u: &mut u,
        v: &mut v,
        tiles: &mut tl,
    };
    step_column(&x, &mut st, &mut cache, &mut scratch, &mut out);
    let l = t.len();
    let dz = (scratch.phi[l - 3] - scratch.phi[l - 1]) / phys.g;
    let lapse = (t[l - 1] - t[l - 3]) / dz * 1000.0;
    assert!(lapse > 2.0, "the column falls by {lapse} K/km");
    assert!((out.lapse_k_per_km - lapse.clamp(2.0, 9.8)).abs() < 1e-9);
}

/// The OLR of the Earth column at 288 K with the cloud fractions `cloud`.
fn earth_olr_with(cloud: &[f64]) -> f64 {
    earth_olr_of(&Physics::earth(), cloud)
}

fn earth_olr_of(phys: &Physics, cloud: &[f64]) -> f64 {
    let phys = phys.clone();
    let (p_half, t, q) = earth_lw_column(288.0);
    let (mut tau, mut tau_w) = (vec![0.0; 17], vec![0.0; 17]);
    radiation::optical_depth(
        &phys,
        radiation::DRY_EARTH,
        &p_half,
        &q,
        &t,
        &mut tau,
        &mut tau_w,
    );
    let (mut up, mut down, mut work) = (
        vec![0.0; 17],
        vec![0.0; 17],
        vec![0.0; radiation::lw_work_len(16)],
    );
    let mut heat = vec![0.0; 16];
    radiation::longwave(
        &phys,
        &p_half,
        &tau,
        &tau_w,
        cloud,
        &q,
        &t,
        288.0_f64.powi(4),
        &mut up,
        &mut down,
        &mut work,
        &mut heat,
    )
    .olr
}

#[test]
fn the_clouds_of_adjacent_layers_overlap_at_most_and_groups_apart_at_random() {
    // One cloud of fraction 0.3 over five adjacent layers of the middle
    // troposphere acts as one cloud of cover 0.3: its effect is 0.3 times
    // that of the overcast, and not that of a cover 1 − 0.7⁵ = 0.83.
    let clear = earth_olr_with(&[0.0; 16]);
    let mut overcast = [0.0; 16];
    let mut part = [0.0; 16];
    for k in 6..11 {
        overcast[k] = 1.0;
        part[k] = 0.3;
    }
    let full = clear - earth_olr_with(&overcast);
    let effect = clear - earth_olr_with(&part);
    assert!(full > 20.0, "overcast effect {full}");
    assert!(
        (effect / full - 0.3).abs() < 0.01,
        "effect {effect} of an overcast {full}"
    );
    // Two clouds of 0.5 with a clear layer between overlap at random: the
    // cover is 0.75, and the effect lies between that of 0.5 and of 1 of the
    // two together.
    let mut two = [0.0; 16];
    two[5] = 0.5;
    two[9] = 0.5;
    let mut both = [0.0; 16];
    both[5] = 1.0;
    both[9] = 1.0;
    let e2 = clear - earth_olr_with(&two);
    let e_both = clear - earth_olr_with(&both);
    assert!(e2 > 0.5 * e_both && e2 < 0.8 * e_both, "{e2} of {e_both}");
    assert!(
        (radiation::overlap(0.2, 0.8, 0.3, 0.6).0 + radiation::overlap(0.2, 0.8, 0.3, 0.6).1 - 1.0)
            .abs()
            < 1e-15
    );
}

#[test]
fn the_free_atmosphere_diffusivity_follows_holtslag_and_boville() {
    use boundary::{FREE_KARMAN, FREE_LENGTH, free_diffusivity, free_length, free_stability};
    assert_eq!(free_stability(0.0), 1.0);
    let mut previous = 1.0;
    for ri in [0.05, 0.1, 0.25, 0.5, 1.0, 3.0] {
        let f = free_stability(ri);
        assert!((f - 1.0 / (1.0 + 10.0 * ri * (1.0 + 8.0 * ri))).abs() < 1e-15);
        assert!(f < previous && f > 0.0);
        previous = f;
    }
    for ri in [-0.01, -0.1, -1.0] {
        assert!((free_stability(ri) - (1.0_f64 - 18.0 * ri).sqrt()).abs() < 1e-15);
    }
    // K = l² |S| F(Ri), with Ri = N² / S².
    let s: f64 = 0.01;
    let z = 5000.0;
    let l = free_length(z);
    for n2 in [-1e-5, 0.0, 1e-5, 4e-4] {
        let want = l * l * s * free_stability(n2 / (s * s));
        let got = free_diffusivity(s * s, n2, z);
        assert!(
            (got - want).abs() < 1e-12 * want.max(1e-9),
            "{n2} {got} {want}"
        );
    }
    assert_eq!(free_diffusivity(0.0, 0.0, z), 0.0);
    // The mixing length: 1/l = 1/(κ z) + 1/λ.
    assert_eq!(free_length(0.0), 0.0);
    assert!((free_length(0.01) / (FREE_KARMAN * 0.01) - 1.0).abs() < 1e-3);
    assert!((free_length(1.0e6) / FREE_LENGTH - 1.0).abs() < 1e-3);
    for z in [10.0, 100.0, 1000.0] {
        let want = 1.0 / (1.0 / (FREE_KARMAN * z) + 1.0 / FREE_LENGTH);
        assert!((free_length(z) - want).abs() < 1e-12 * want);
    }
}

#[test]
fn the_free_diffusivity_at_one_interface_matches_the_hand_value() {
    // dz = 1780 m, S = 0.056 1/s (du = 99.7 m/s), N² = 1.5e-4 1/s², z = 9000 m.
    // l = 1 / (1/(0.4 · 9000) + 1/30) = 29.75 m, so l² = 885.2 m².
    // Ri = N² / S² = 1.5e-4 / 3.136e-3 = 0.04783.
    // F = 1 / (1 + 10 Ri (1 + 8 Ri)) = 1 / (1 + 0.4783 · 1.3827) = 0.6019.
    // K = l² S F = 885.2 · 0.056 · 0.6019 = 29.84 m²/s.
    let dz = 1780.0;
    let du = 0.056 * dz;
    let k = boundary::free_diffusivity(du * du / (dz * dz), 1.5e-4, 9000.0);
    assert!((k / 29.84 - 1.0).abs() < 0.05, "{k}");
}

#[test]
fn a_wind_spike_of_two_levels_in_the_free_air_decays_in_a_day() {
    let phys = Physics::earth();
    let (p_half, p_full, mut t, mut q) = earth_column(0.7, 290.0);
    let (mut u, mut v) = (vec![0.0; 16], vec![0.0; 16]);
    u[6] = 50.0;
    u[7] = -50.0;
    let mut tl = tiles();
    let dt = 600.0;
    for _ in 0..144 {
        let mut scratch = scratch_for(&p_half, &t, 0.0);
        let x = BoundaryIn {
            p_half: &p_half,
            p_full: &p_full,
            phi_s: 0.0,
            lw_down: 330.0,
            sw_absorbed: [0.0; 3],
            oro_a1: 0.0,
            dt,
        };
        boundary::solve(
            &phys,
            &x,
            &mut t,
            &mut q,
            &mut u,
            &mut v,
            &mut tl,
            &mut scratch,
        );
    }
    let spike = (u[6] - u[7]).abs();
    // Without the free diffusion the spike stays at 100 m/s. The bounds fail for a K 3x too large (28) or 3x too small (above 60).
    assert!(spike < 55.0, "{spike}");
    assert!(spike > 36.0, "{spike}");
    assert!(u.iter().all(|x| x.is_finite() && x.abs() < 50.0));
}

/// The ozone band lowers the clear-sky OLR of the Earth column by about the
/// 10 W/m² of Kiehl and Trenberth (1997), and the transmittance of its terms
/// is 1 with no ozone.
#[test]
fn the_ozone_band_lowers_the_clear_sky_olr() {
    let clear = [0.0; 16];
    let with = earth_olr_with(&clear);
    let none = Physics {
        ozone_lw: 0.0,
        ..Physics::earth()
    };
    let without = earth_olr_of(&none, &clear);
    let drop = without - with;
    assert!((5.0..12.0).contains(&drop), "{drop} W/m²");
    let shares: f64 = radiation::OZONE_TERMS.iter().map(|t| t[0]).sum();
    assert!((shares - 1.0).abs() < 2e-3, "{shares}");
}

/// The clear air of the Earth reflects the Rayleigh albedo of Lacis and
/// Hansen (1974, Eq. 41) at `μ0 = 0.5`, all of it in the visible band, and
/// the 0.016 of the aerosols (Yu et al. 2006) in both bands.
#[test]
fn the_clear_air_reflects_the_rayleigh_albedo_and_the_aerosols() {
    let phys = Physics::earth();
    let vis = isotherm_world::black_body_fraction(isotherm_world::VISIBLE_EDGE_M, 5772.0);
    let rayleigh = 0.28 / (1.0 + 6.43 * radiation::MU0_EFFECTIVE);
    let aerosol = 0.016;
    assert_eq!(phys.r_clear[1], aerosol);
    let whole = phys.r_clear[0] * vis + phys.r_clear[1] * (1.0 - vis);
    assert!(
        (whole - rayleigh - aerosol).abs() < 1e-3,
        "{whole} {rayleigh}"
    );
}
