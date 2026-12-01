//! Simplified Betts-Miller convection (Frierson 2007, sections 2a-d;
//! PLAN 4.3).

use super::{CP, Physics, Scratch};
use crate::model::saturation;

/// The result of the convection of a column.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ConvectionOut {
    /// The rain, in kg/m².
    pub rain: f64,
    /// The level of zero buoyancy. `None` without convection.
    pub top: Option<usize>,
    /// The base of the cloud: the lowest level where the parcel is saturated.
    pub base: usize,
    /// The convection of the shallow scheme: no rain.
    pub shallow: bool,
}

/// The temperature of the parcel of the lowest level at each level, in
/// `t_ref`, and its humidity in `q_parcel`: dry to its lifting condensation
/// level, then along the pseudo-adiabat where `c_p T + L_v q_s(T, p) + Φ` is
/// constant. Each saturated level starts Newton's method from the converged
/// temperature of the level below and iterates to `|f| < 10⁻⁶ c_p` (at most
/// 20 times). Returns the base level.
pub fn parcel(
    phys: &Physics,
    p_full: &[f64],
    phi: &[f64],
    t: &[f64],
    q: &[f64],
    t_ref: &mut [f64],
    q_parcel: &mut [f64],
) -> usize {
    parcel_with(phys, p_full, phi, t, q, t_ref, q_parcel, 20)
}

/// [`parcel`] with the cap of the Newton iterations given.
#[allow(clippy::too_many_arguments)]
pub fn parcel_with(
    phys: &Physics,
    p_full: &[f64],
    phi: &[f64],
    t: &[f64],
    q: &[f64],
    t_ref: &mut [f64],
    q_parcel: &mut [f64],
    max_iterations: usize,
) -> usize {
    let l = t.len();
    assert!(l >= 2, "a column has at least two levels");
    let b = l - 1;
    let s0 = CP * t[b] + phi[b];
    let h0 = s0 + phys.lv * q[b];
    let mut base = b;
    let mut found = false;
    let mut last = 0.0_f64;
    for k in (0..l).rev() {
        let dry = (s0 - phi[k]) / CP;
        let (qs, _) = saturation(dry, p_full[k]);
        if q[b] <= qs {
            t_ref[k] = dry;
            q_parcel[k] = q[b];
        } else {
            if !found {
                base = k;
                found = true;
            }
            // The root lies above `dry`, where `f < 0`. Newton's method runs
            // inside a bracket, because `q_s` is capped and has no slope
            // where it reaches 1.
            let resid = |tp: f64| {
                let (qs, dqs) = saturation(tp, p_full[k]);
                (CP * tp + phys.lv * qs + phi[k] - h0, CP + phys.lv * dqs)
            };
            let (mut lo, mut hi) = (dry, dry + 20.0);
            for _ in 0..12 {
                if resid(hi).0 >= 0.0 {
                    break;
                }
                lo = hi;
                hi = dry + 2.0 * (hi - dry);
            }
            let mut tp = if last > lo && last < hi {
                last
            } else {
                dry + 0.5 * (hi - dry)
            };
            for _ in 0..max_iterations {
                let (f, df) = resid(tp);
                if f.abs() < 1e-6 * CP {
                    break;
                }
                if f < 0.0 {
                    lo = tp;
                } else {
                    hi = tp;
                }
                let next = tp - f / df;
                tp = if next > lo && next < hi {
                    next
                } else {
                    0.5 * (lo + hi)
                };
            }
            last = tp;
            t_ref[k] = tp;
            q_parcel[k] = saturation(tp, p_full[k]).0;
        }
    }
    base
}

/// The virtual temperature, in K.
fn virtual_t(t: f64, q: f64) -> f64 {
    t * (1.0 + 0.608 * q)
}

/// Applies the convection of one step `dt` to `t` and `q`. `scratch.phi`
/// holds the geopotential of the levels.
///
/// The buoyancy of the parcel uses the virtual temperature (Frierson 2007,
/// section 2d). From the ground to the level of zero buoyancy, `T` and `q`
/// relax to `T_ref` and `q_ref = RH q_s(T_ref)` with `Δt/τ` (clipped at 1),
/// and the precipitations `P_T` and `P_q` follow (section 2a):
///
/// - `P_T > 0` and `P_q > 0`: deep convection. `T_ref` is shifted by a
///   constant so that `P_T = P_q` (`c_p T + L_v q` is conserved), and `P_q`
///   falls as rain.
/// - `P_T > 0` and `P_q ≤ 0`: the "qref" shallow scheme (Eqs. 10-15). `q_ref`
///   is scaled by one factor and `T_ref` shifted by one constant so that
///   both net tendencies are 0. No rain.
/// - `P_T ≤ 0`: no convection.
pub fn sbm(
    phys: &Physics,
    p_half: &[f64],
    p_full: &[f64],
    t: &mut [f64],
    q: &mut [f64],
    dt: f64,
    scratch: &mut Scratch,
) -> ConvectionOut {
    let l = t.len();
    let mut out = ConvectionOut {
        base: parcel(
            phys,
            p_full,
            &scratch.phi,
            t,
            q,
            &mut scratch.t_ref,
            &mut scratch.dq_conv,
        ),
        ..Default::default()
    };
    // The first run of buoyant levels above the ground; its upper end is the
    // level of zero buoyancy.
    let mut top = None;
    for k in (0..l - 1).rev() {
        if virtual_t(scratch.t_ref[k], scratch.dq_conv[k]) > virtual_t(t[k], q[k]) {
            top = Some(k);
        } else if top.is_some() {
            break;
        }
    }
    let Some(top) = top else {
        return out;
    };
    let f = (dt / phys.tau_sbm).min(1.0);
    let (mut p_t, mut p_q, mut mass) = (0.0, 0.0, 0.0);
    let (mut q_sum, mut qref_sum) = (0.0, 0.0);
    for k in top..l {
        let m = (p_half[k + 1] - p_half[k]) / phys.g;
        let (qs, _) = saturation(scratch.t_ref[k], p_full[k]);
        scratch.q_ref[k] = phys.rh_sbm * qs;
        scratch.dt_conv[k] = -(t[k] - scratch.t_ref[k]) * f;
        scratch.dq_conv[k] = -(q[k] - scratch.q_ref[k]) * f;
        p_t += CP / phys.lv * scratch.dt_conv[k] * m;
        p_q -= scratch.dq_conv[k] * m;
        mass += m;
        q_sum += q[k] * m;
        qref_sum += scratch.q_ref[k] * m;
    }
    if p_t <= 0.0 {
        return out;
    }
    out.top = Some(top);
    if p_q > 0.0 {
        let shift = (p_q - p_t) * phys.lv / (CP * f * mass);
        for k in top..l {
            scratch.dt_conv[k] += f * shift;
        }
        out.rain = p_q;
    } else {
        // The qref scheme: q_ref2 = f_q q_ref with f_q = Σ q / Σ q_ref, and
        // T_ref2 = T_ref − mean(T_ref − T).
        let fq = q_sum / qref_sum;
        let mut mean_t = 0.0;
        for k in top..l {
            let m = (p_half[k + 1] - p_half[k]) / phys.g;
            mean_t += (scratch.t_ref[k] - t[k]) * m;
        }
        mean_t /= mass;
        for k in top..l {
            scratch.dq_conv[k] = -(q[k] - fq * scratch.q_ref[k]) * f;
            scratch.dt_conv[k] = -(t[k] - (scratch.t_ref[k] - mean_t)) * f;
        }
        out.shallow = true;
    }
    for k in top..l {
        t[k] += scratch.dt_conv[k];
        q[k] += scratch.dq_conv[k];
    }
    out
}

/// The dry convective adjustment of Manabe, Smagorinsky and Strickler (1965):
/// each pair of neighboring levels with `θ` decreasing upward is mixed to
/// the one `θ` that keeps `∫ c_p T dp` of the pair. The humidity and the wind
/// are mixed with the mass of the levels, and the kinetic energy that this
/// removes heats the pair. The sweeps from the ground to the
/// top repeat until no pair is unstable. Returns the number of sweeps.
pub fn dry_adjust(
    p_half: &[f64],
    p_full: &[f64],
    t: &mut [f64],
    q: &mut [f64],
    u: &mut [f64],
    v: &mut [f64],
) -> usize {
    let l = t.len();
    let pi: Vec<f64> = p_full
        .iter()
        .map(|p| (p / 1.0e5).powf(super::KAPPA))
        .collect();
    let dp: Vec<f64> = (0..l).map(|k| p_half[k + 1] - p_half[k]).collect();
    for sweep in 0..200 {
        let mut mixed = false;
        for k in (0..l - 1).rev() {
            let (a, b) = (k, k + 1);
            // The tolerance keeps rounding from mixing a neutral pair.
            if t[a] / pi[a] >= t[b] / pi[b] * (1.0 - 1e-12) {
                continue;
            }
            mixed = true;
            let w = dp[a] + dp[b];
            let um = (u[a] * dp[a] + u[b] * dp[b]) / w;
            let vm = (v[a] * dp[a] + v[b] * dp[b]) / w;
            let qm = (q[a] * dp[a] + q[b] * dp[b]) / w;
            // The kinetic energy that the mixing of the wind removes goes
            // into the heat of the pair.
            let ke = |k: usize| 0.5 * dp[k] * (u[k] * u[k] + v[k] * v[k]);
            let lost = ke(a) + ke(b) - 0.5 * w * (um * um + vm * vm);
            let heat = t[a] * dp[a] + t[b] * dp[b] + lost / super::CP;
            let theta = heat / (pi[a] * dp[a] + pi[b] * dp[b]);
            t[a] = theta * pi[a];
            t[b] = theta * pi[b];
            (q[a], q[b], u[a], u[b], v[a], v[b]) = (qm, qm, um, um, vm, vm);
        }
        if !mixed {
            return sweep;
        }
    }
    200
}
