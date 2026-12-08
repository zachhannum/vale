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
    let theta: Vec<f64> = (0..cells).map(|i| t[i] + dry * s.height_m[i]).collect();
    let wind: Vec<_> = (0..cells)
        .map(|i| add(scale(p.east[i], east[i]), scale(p.north[i], north[i])))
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
