#![allow(clippy::needless_range_loop)]
//! Tests of the longwave of `atmos::radiation`: the Simple Spectral Model of
//! Williams (2025) on the Earth column.

use isotherm_sim::atmos::radiation::{self, LongwaveOut, LwBuf};
use isotherm_sim::atmos::{CP, Physics, SIGMA};

const P0: f64 = 101_325.0;
const ETA16: [f64; 17] = [
    0.0, 0.01, 0.03, 0.06, 0.10, 0.15, 0.21, 0.28, 0.36, 0.45, 0.55, 0.65, 0.74, 0.82, 0.89, 0.95,
    1.0,
];

/// The saturation vapor pressure in Pa (Clausius-Clapeyron from 273.16 K).
fn es(t: f64) -> f64 {
    610.78 * (-(2.5e6 / 461.5) * (1.0 / t - 1.0 / 273.16)).exp()
}

/// The Earth column of the prototype of the scheme: `ts` at the ground,
/// 6.5 K/km up to 71.5 K below `ts` (at least 180 K) and isothermal above,
/// and the relative humidity 0.95 for `σ > 0.5` and `0.95 σ / 0.5` above, on
/// the sigma levels `eta` at `ps`. `rh` scales the humidity.
fn column(ts: f64, ps: f64, rh: f64, eta: &[f64]) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let gamma = 6.5e-3;
    let t_trop = (ts - 71.5).max(180.0);
    let p_half: Vec<f64> = eta.iter().map(|e| e * ps).collect();
    let l = eta.len() - 1;
    let mut t = vec![0.0; l];
    let mut q = vec![0.0; l];
    for k in 0..l {
        let p = 0.5 * (p_half[k] + p_half[k + 1]);
        let sigma = p / ps;
        let z = ts / gamma * (1.0 - sigma.powf(287.0 * gamma / 9.81));
        t[k] = (ts - gamma * z).max(t_trop);
        let r = rh
            * if sigma > 0.5 {
                0.95
            } else {
                0.95 * sigma / 0.5
            };
        let e = (r * es(t[k])).min(0.5 * p);
        q[k] = 0.622 * e / (p - 0.378 * e);
    }
    (p_half, t, q)
}

struct Lw {
    out: LongwaveOut,
    up: Vec<f64>,
    down: Vec<f64>,
    heat: Vec<f64>,
}

fn solve(phys: &Physics, p_half: &[f64], t: &[f64], q: &[f64], cloud: &[f64], ts: f64) -> Lw {
    let l = t.len();
    let (mut up, mut down, mut heat) = (vec![0.0; l + 1], vec![0.0; l + 1], vec![0.0; l]);
    let mut buf = LwBuf::new(l);
    let out = radiation::longwave(
        phys,
        0.0,
        p_half,
        q,
        cloud,
        t,
        ts.powi(4),
        &mut buf,
        &mut up,
        &mut down,
        &mut heat,
    );
    Lw {
        out,
        up,
        down,
        heat,
    }
}

fn earth(ts: f64, co2: f64, rh: f64) -> LongwaveOut {
    let mut phys = Physics::earth();
    phys.co2_ppm = co2;
    let (p_half, t, q) = column(ts, P0, rh, &ETA16);
    solve(&phys, &p_half, &t, &q, &[0.0; 16], ts).out
}

// The prototype of the scheme (our own Python script, 120 levels in log
// pressure) gives, for the same column and the same 16 bands: OLR 267.3 and
// surface downward flux 289.3 W/m² at 288 K, a feedback of 2.30 W/m²/K from
// 288 to 289 K, and -3.87 W/m² for 280 to 560 ppm. With 400 equal bands it
// gives 268.6, 292.8, 2.26 and -3.76.

#[test]
fn the_clear_sky_fluxes_of_the_earth_are_near_the_prototype() {
    let out = earth(288.0, 280.0, 1.0);
    println!("OLR {:.1}, surface down {:.1}", out.olr, out.down_surface);
    // The observed clear-sky downward flux is 314 W/m² (Wild et al. 2019);
    // the scheme has no O3, CH4, N2O and minor CO2 bands.
    assert!((262.0..=275.0).contains(&out.olr), "{}", out.olr);
    assert!(
        (280.0..=300.0).contains(&out.down_surface),
        "{}",
        out.down_surface
    );
    assert!((out.up_surface - SIGMA * 288.0_f64.powi(4)).abs() < 1e-9);
}

#[test]
fn the_clear_sky_feedback_at_fixed_humidity_is_near_two() {
    let slope = (earth(290.0, 280.0, 1.0).olr - earth(270.0, 280.0, 1.0).olr) / 20.0;
    println!("dOLR/dTs {slope:.2} W/m2/K");
    // Williams (2025): about 2; Koll and Cronin (2018): about 2.
    assert!((1.8..=2.6).contains(&slope), "{slope}");
}

#[test]
fn doubling_the_co2_lowers_the_olr_by_three_to_four_watts() {
    let d = earth(288.0, 280.0, 1.0).olr - earth(288.0, 560.0, 1.0).olr;
    println!("OLR(280) - OLR(560) = {d:.2} W/m2");
    assert!((3.0..=4.5).contains(&d), "{d}");
}

#[test]
fn a_dry_column_without_co2_is_transparent() {
    let mut phys = Physics::earth();
    phys.co2_ppm = 0.0;
    for ts in [150.0, 200.0, 250.0, 288.0, 320.0, 350.0] {
        let (p_half, t, q) = column(ts, P0, 0.0, &ETA16);
        let lw = solve(&phys, &p_half, &t, &q, &[0.0; 16], ts);
        let want = SIGMA * ts.powi(4);
        assert!(
            (lw.out.olr - want).abs() < 5e-3 * want,
            "{ts}: {}",
            lw.out.olr
        );
        assert!(lw.out.down_surface < 1e-9, "{}", lw.out.down_surface);
        // The ground emits `σT⁴` in all bands together, as the budget of the
        // model counts it.
        assert!((lw.out.up_surface - want).abs() < 1e-12 * want);
        assert!(lw.heat.iter().all(|h| h.abs() < 1e-9));
    }
}

#[test]
fn the_longwave_closes_the_energy_budget_with_clouds() {
    let mut phys = Physics::earth();
    phys.co2_ppm = 400.0;
    let (p_half, t, q) = column(295.0, P0, 0.8, &ETA16);
    let mut cloud = [0.0; 16];
    cloud[5..9].fill(0.6);
    cloud[13] = 0.3;
    let lw = solve(&phys, &p_half, &t, &q, &cloud, 295.0);
    let stored: f64 = (0..16)
        .map(|k| lw.heat[k] * CP * (p_half[k + 1] - p_half[k]) / phys.g)
        .sum();
    // The air gains what enters at the ground and loses what leaves the top.
    let net = (lw.up[16] - lw.down[16]) - (lw.up[0] - lw.down[0]);
    assert!((stored - net).abs() < 1e-9 * lw.out.olr, "{stored} {net}");
    assert_eq!(lw.out.olr, lw.up[0]);
    assert_eq!(lw.down[0], 0.0);
    let clear = solve(&phys, &p_half, &t, &q, &[0.0; 16], 295.0);
    assert!(lw.out.olr < clear.out.olr);
    assert!(lw.out.down_surface > clear.out.down_surface);
}

#[test]
fn the_longwave_stays_finite_for_other_planets() {
    let mut phys = Physics::earth();
    for ps in [1.0e4, 1.0e5, 1.0e6] {
        for ts in [200.0, 250.0, 290.0, 330.0] {
            let (p_half, t, q) = column(ts, ps, 0.8, &ETA16);
            let lw = solve(&phys, &p_half, &t, &q, &[0.0; 16], ts);
            let sfc = SIGMA * ts.powi(4);
            println!(
                "ps {ps:.0e} ts {ts}: OLR {:.1} down {:.1} of {sfc:.1}",
                lw.out.olr, lw.out.down_surface
            );
            assert!(lw.out.olr.is_finite() && lw.out.olr > 0.0 && lw.out.olr <= 1.001 * sfc);
            assert!(lw.out.down_surface.is_finite() && lw.out.down_surface < sfc);
            assert!(lw.heat.iter().all(|h| h.is_finite()));
        }
    }
    // More CO2 and more air both lower the OLR.
    phys.co2_ppm = 280.0;
    let (p_half, t, q) = column(288.0, 1.0e5, 1.0, &ETA16);
    let lo = solve(&phys, &p_half, &t, &q, &[0.0; 16], 288.0).out.olr;
    phys.co2_ppm = 2800.0;
    let hi = solve(&phys, &p_half, &t, &q, &[0.0; 16], 288.0).out.olr;
    assert!(hi < lo);
}

#[test]
fn negative_humidity_acts_as_zero() {
    let phys = Physics::earth();
    let (p_half, t, q) = column(288.0, P0, 0.7, &ETA16);
    let mut negative = q.clone();
    negative[5] = -1e-3;
    let mut zero = q.clone();
    zero[5] = 0.0;
    let a = solve(&phys, &p_half, &t, &negative, &[0.0; 16], 288.0);
    let b = solve(&phys, &p_half, &t, &zero, &[0.0; 16], 288.0);
    assert_eq!(a.heat, b.heat);
    assert_eq!(a.out, b.out);
}
