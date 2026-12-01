//! Simplified Betts-Miller convection (Frierson 2007, sections 2a-c;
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

/// The temperature of the parcel of the lowest level at each level: dry to
/// its lifting condensation level, then along the pseudo-adiabat where
/// `c_p T + L_v q_s(T, p) + Φ` is constant (three Newton iterations).
/// Returns the base level.
pub fn parcel(
    phys: &Physics,
    p_full: &[f64],
    phi: &[f64],
    t: &[f64],
    q: &[f64],
    t_ref: &mut [f64],
) -> usize {
    let l = t.len();
    let b = l - 1;
    let s0 = CP * t[b] + phi[b];
    let h0 = s0 + phys.lv * q[b];
    let mut base = b;
    let mut found = false;
    for k in (0..l).rev() {
        let dry = (s0 - phi[k]) / CP;
        let (qs, _) = saturation(dry, p_full[k]);
        if q[b] <= qs {
            t_ref[k] = dry;
        } else {
            if !found {
                base = k;
                found = true;
            }
            let mut tp = dry;
            for _ in 0..3 {
                let (qs, dqs) = saturation(tp, p_full[k]);
                let f = CP * tp + phys.lv * qs + phi[k] - h0;
                tp -= f / (CP + phys.lv * dqs);
            }
            t_ref[k] = tp;
        }
    }
    base
}

/// Applies the convection of one step `dt` to `t` and `q`. `scratch.phi`
/// holds the geopotential of the levels.
///
/// Where the parcel has CAPE, `T` and `q` relax to `T_ref` and
/// `q_ref = RH q_s(T_ref)` with `Δt/τ` (clipped at 1), from the ground to the
/// level of zero buoyancy. If both precipitations are positive, `T_ref` is
/// shifted by a constant so that `P_T = P_q`: `c_p T + L_v q` is conserved
/// and `P_q` falls as rain. Otherwise the shallow scheme applies: no rain,
/// and the two mass means of the tendencies are removed. This form of the
/// shallow scheme is the simplest that conserves the enthalpy and the water;
/// it replaces the one of Frierson (2007), section 2c.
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
    let mut out = ConvectionOut::default();
    out.base = parcel(phys, p_full, &scratch.phi, t, q, &mut scratch.t_ref);
    // The first run of buoyant levels above the ground; its upper end is the
    // level of zero buoyancy.
    let mut top = None;
    for k in (0..l - 1).rev() {
        if scratch.t_ref[k] > t[k] {
            top = Some(k);
        } else if top.is_some() {
            break;
        }
    }
    let Some(top) = top else {
        return out;
    };
    out.top = Some(top);
    let f = (dt / phys.tau_sbm).min(1.0);
    let (mut p_t, mut p_q, mut mass, mut dq_sum) = (0.0, 0.0, 0.0, 0.0);
    for k in top..l {
        let m = (p_half[k + 1] - p_half[k]) / phys.g;
        let (qs, _) = saturation(scratch.t_ref[k], p_full[k]);
        scratch.q_ref[k] = phys.rh_sbm * qs;
        scratch.dt_conv[k] = -(t[k] - scratch.t_ref[k]) * f;
        scratch.dq_conv[k] = -(q[k] - scratch.q_ref[k]) * f;
        p_t += CP / phys.lv * scratch.dt_conv[k] * m;
        p_q -= scratch.dq_conv[k] * m;
        mass += m;
        dq_sum += scratch.dq_conv[k] * m;
    }
    if p_q > 0.0 {
        let shift = (p_q - p_t) * phys.lv / (CP * f * mass);
        for k in top..l {
            scratch.dt_conv[k] += f * shift;
        }
        out.rain = p_q;
    } else {
        let dt_sum: f64 = (top..l)
            .map(|k| scratch.dt_conv[k] * (p_half[k + 1] - p_half[k]) / phys.g)
            .sum();
        for k in top..l {
            scratch.dt_conv[k] -= dt_sum / mass;
            scratch.dq_conv[k] -= dq_sum / mass;
            if q[k] + scratch.dq_conv[k] < 0.0 {
                out.top = None;
                return out;
            }
        }
        out.shallow = true;
    }
    for k in top..l {
        t[k] += scratch.dt_conv[k];
        q[k] += scratch.dq_conv[k];
    }
    out
}
