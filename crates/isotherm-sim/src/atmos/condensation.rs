//! Large-scale condensation: the removal of the supersaturation with latent
//! heat; the water falls to the ground at once (Frierson et al. 2006;
//! PLAN 4.4).

use super::{CP, Physics};
use crate::model::saturation;

/// Condenses the supersaturation of each level, from the top. `q_s` is the
/// formula of Bolton (1980) of tier 1 at the pressure of the level. The step
/// `δq = (q − q_s) / (1 + (L_v/c_p) ∂q_s/∂T)` is repeated until the level is
/// saturated, so the level ends at RH ≤ 1. Returns the rain, in kg/m².
pub fn condense(
    phys: &Physics,
    p_half: &[f64],
    p_full: &[f64],
    t: &mut [f64],
    q: &mut [f64],
) -> f64 {
    let mut rain = 0.0;
    for k in 0..t.len() {
        let dp = p_half[k + 1] - p_half[k];
        for _ in 0..12 {
            let (qs, dqs) = saturation(t[k], p_full[k]);
            let excess = q[k] - qs;
            if excess <= 1e-12 * qs.max(1e-12) {
                break;
            }
            let dq = excess / (1.0 + phys.lv / CP * dqs);
            q[k] -= dq;
            t[k] += phys.lv / CP * dq;
            rain += dq * dp / phys.g;
        }
    }
    rain
}
