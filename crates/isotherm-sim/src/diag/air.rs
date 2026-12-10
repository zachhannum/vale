//! Air masses. The surface wind carries the air, and the air takes on the
//! temperature of the surface below it over a time scale `τ`:
//! `A / τ + u · ∇A = θ / τ`, with `θ` the temperature of the surface at the
//! dry lapse rate. This is the transformation of an air mass over a surface
//! of another temperature (Garratt 1992, chapter 3).

use super::{Planet, Tune};
use crate::grid::{add, dot, scale};

/// The time scale of the air of each cell, in s, with the insolation `q` of
/// the month, in W/m².
fn time_scale(p: &Planet, tune: &Tune, i: usize, q: f64) -> f64 {
    const DAY: f64 = 86_400.0;
    if !p.setup.land[i] {
        return tune.air_sea_days * DAY;
    }
    let s0 = p.setup.sky.s_star;
    let sun = ((q - s0 / 10.0) / (s0 / 10.0)).clamp(0.0, 1.0);
    DAY * (tune.air_dark_days + sun * (tune.air_sunlit_days - tune.air_dark_days))
}

/// The depth of the subcloud mixed layer over the sea, in m (Betts and
/// Ridgway 1989).
pub const SUBCLOUD_M: f64 = 600.0;
/// The radiative cooling of the clear lower troposphere, in K/s: about
/// 2 K/day (Manabe and Strickler 1964).
pub const RADIATIVE_COOLING_K_S: f64 = 2.0 / 86_400.0;
/// The heat flux that the mixed layer entrains at its top, as a share of
/// the surface flux (Tennekes 1973; Stull 1988, chapter 11).
pub const ENTRAINMENT: f64 = 0.2;

/// The amount by which the air over open water is colder than the water,
/// in K, at the wind `speed`, in m/s. The sensible heat of the sea warms the
/// subcloud layer, and with the heat that the layer entrains at its top it
/// balances the radiative cooling of the layer:
/// `ρ c_p C_H U ΔT (1 + e) = ρ c_p h Q`.
pub fn sea_air_gap(p: &Planet, speed: f64) -> f64 {
    SUBCLOUD_M * RADIATIVE_COOLING_K_S / ((1.0 + ENTRAINMENT) * p.setup.params.exchange * speed)
}

/// The temperature of the air of one month at the height of each cell, in
/// K, from the surface temperature `t` at the height of each cell, the
/// wind, and the insolation `q`.
pub fn air_masses(
    p: &Planet,
    tune: &Tune,
    t: &[f64],
    east: &[f64],
    north: &[f64],
    q: &[f64],
) -> Vec<f64> {
    let s = &p.setup;
    let cells = p.len();
    let dry = s.gravity / s.params.cp;
    let wind: Vec<_> = (0..cells)
        .map(|i| add(scale(p.east[i], east[i]), scale(p.north[i], north[i])))
        .collect();
    let theta: Vec<f64> = (0..cells)
        .map(|i| {
            let mut v = t[i] + dry * s.height_m[i];
            if !s.land[i] {
                let ice = ((super::SEA_FREEZE_K + 1.0 - t[i]) / 4.0).clamp(0.0, 1.0);
                let speed = east[i].hypot(north[i]) / tune.surface_wind + tune.gust_m_s;
                v -= (1.0 - ice) * sea_air_gap(p, speed);
            }
            v
        })
        .collect();
    // The inflow weight of each edge, in 1/s.
    let mut inflow = vec![[0.0f64; 4]; cells];
    let mut relax = vec![0.0; cells];
    for i in 0..cells {
        relax[i] = 1.0 / time_scale(p, tune, i, q[i]);
        let area = p.grid.area(i) * s.radius_m;
        for (k, e) in p.grid.edges(i).iter().enumerate() {
            let j = e.neighbor as usize;
            let u = scale(add(wind[i], wind[j]), 0.5);
            let flux = dot(u, e.normal) * e.length / area;
            if flux < 0.0 {
                inflow[i][k] = -flux;
            }
        }
    }
    let mut a = theta.clone();
    for _ in 0..tune.air_sweeps {
        let mut change = 0.0f64;
        for i in 0..cells {
            let mut num = relax[i] * theta[i];
            let mut den = relax[i];
            for (k, e) in p.grid.edges(i).iter().enumerate() {
                let w = inflow[i][k];
                if w > 0.0 {
                    num += w * a[e.neighbor as usize];
                    den += w;
                }
            }
            let v = num / den;
            change = change.max((v - a[i]).abs());
            a[i] = v;
        }
        if change < 0.01 {
            break;
        }
    }
    (0..cells).map(|i| a[i] - dry * s.height_m[i]).collect()
}
