//! Diagnostic clouds of each level: relative humidity (Slingo 1987),
//! convective cloud (Slingo 1987), and marine stratus from the stability of
//! the lower troposphere (Klein and Hartmann 1993), with maximum-random
//! overlap (Geleyn and Hollingsworth 1979). PLAN 4.6.

use super::{DAY_S, KAPPA, Physics};
use crate::model::saturation;

/// The input of the clouds of one column.
pub struct CloudIn<'a> {
    pub p_full: &'a [f64],
    pub t: &'a [f64],
    pub q: &'a [f64],
    /// The surface pressure, in Pa.
    pub p_s: f64,
    /// The convective rain of the last step, in kg/(m² s), with the base and
    /// the top level of the convection (`top` is the smaller index).
    pub conv_rain: f64,
    pub conv_base: usize,
    pub conv_top: Option<usize>,
    /// The share of open water in the column. The stratus needs it.
    pub water_share: f64,
}

/// The cloud fraction of each level, in `cloud`: the largest of the three
/// kinds.
///
/// ```text
/// c_RH   = clamp((RH − RH_c)/(1 − RH_c), 0, 1)²
/// c_conv = clamp(0.245 + 0.125 ln P[mm/day], 0, 0.8)     base to top of convection
/// c_st   = clamp(0.057 (θ_700 − θ_surf) − 0.5573, 0, 1)  one level under the inversion
/// ```
///
/// `θ_700` is at the pressure `stratus_top p_s` (own choice for worlds
/// with another `p_s`), and the stratus sits in the level nearest to
/// `stratus_layer p_s` (own choice of the layer).
pub fn layer_clouds(phys: &Physics, x: &CloudIn, cloud: &mut [f64]) {
    let l = x.t.len();
    for k in 0..l {
        let (qs, _) = saturation(x.t[k], x.p_full[k]);
        let rh = x.q[k] / qs;
        let c = ((rh - phys.rh_crit) / (1.0 - phys.rh_crit)).clamp(0.0, 1.0);
        cloud[k] = c * c;
    }
    let mm_day = x.conv_rain * DAY_S;
    if let (Some(top), true) = (x.conv_top, mm_day > 0.0) {
        let c =
            (phys.conv_cloud[0] + phys.conv_cloud[1] * mm_day.ln()).clamp(0.0, phys.conv_cloud_max);
        for k in top..=x.conv_base.min(l - 1) {
            cloud[k] = cloud[k].max(c);
        }
    }
    if x.water_share > 0.0 {
        let c = x.water_share * stratus(phys, x, &*cloud);
        if c > 0.0 {
            let target = phys.stratus_layer * x.p_s;
            let k = (0..l)
                .min_by(|&a, &b| {
                    (x.p_full[a] - target)
                        .abs()
                        .total_cmp(&(x.p_full[b] - target).abs())
                })
                .unwrap_or(l - 1);
            cloud[k] = cloud[k].max(c);
        }
    }
}

/// The stratus of Klein and Hartmann: `0.057 LTS − 0.5573`, clamped.
fn stratus(phys: &Physics, x: &CloudIn, _cloud: &[f64]) -> f64 {
    let l = x.t.len();
    let theta = |t: f64, p: f64| t * (x.p_s / p).powf(KAPPA);
    let target = phys.stratus_top * x.p_s;
    // The temperature at `target`, linear in ln p between the levels.
    let t_top = if target <= x.p_full[0] {
        x.t[0]
    } else {
        let mut t = x.t[l - 1];
        for k in 0..l - 1 {
            if x.p_full[k + 1] >= target {
                let w = (target / x.p_full[k]).ln() / (x.p_full[k + 1] / x.p_full[k]).ln();
                t = x.t[k] + w * (x.t[k + 1] - x.t[k]);
                break;
            }
        }
        t
    };
    let lts = theta(t_top, target) - theta(x.t[l - 1], x.p_full[l - 1]);
    (phys.stratus[0] * lts - phys.stratus[1]).clamp(0.0, 1.0)
}

/// The total cloud cover with maximum-random overlap: the largest fraction
/// of each group of adjacent cloudy levels, and `C = 1 − Π (1 − c_group)`.
pub fn total_cover(cloud: &[f64]) -> f64 {
    let mut clear = 1.0;
    let mut group = 0.0_f64;
    for &c in cloud {
        if c > 0.0 {
            group = group.max(c);
        } else {
            clear *= 1.0 - group;
            group = 0.0;
        }
    }
    1.0 - clear * (1.0 - group)
}
