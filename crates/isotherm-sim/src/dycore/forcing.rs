//! The forcing of the dry tests: the relaxation of Held and Suarez (1994),
//! and the initial state of Jablonowski and Williamson (2006, Q. J. R.
//! Meteorol. Soc. 132, 2943–2975).

use std::f64::consts::PI;

use crate::dycore::Mesh;
use crate::dycore::cases::lat_lon;
use crate::dycore::step::Core;
use crate::dycore::vertical::{KAPPA, R};
use crate::grid::{Vector, cross, dot, normalize, scale};

const DAY: f64 = 86400.0;

/// The relaxation of the temperature to an equilibrium and the friction of
/// the lower levels (Held and Suarez 1994).
#[derive(Clone, Copy, Debug)]
pub struct HeldSuarez {
    /// The rates of the temperature in the free air and at the surface, in
    /// 1/s.
    pub k_a: f64,
    pub k_s: f64,
    /// The rate of the friction at the surface.
    pub k_f: f64,
    /// The top of the boundary layer in σ.
    pub sigma_b: f64,
    pub delta_t: f64,
    pub delta_theta: f64,
    pub t_min: f64,
    pub p0: f64,
}

impl HeldSuarez {
    pub fn new() -> HeldSuarez {
        HeldSuarez {
            k_a: 1.0 / (40.0 * DAY),
            k_s: 1.0 / (4.0 * DAY),
            k_f: 1.0 / DAY,
            sigma_b: 0.7,
            delta_t: 60.0,
            delta_theta: 10.0,
            t_min: 200.0,
            p0: 1.0e5,
        }
    }

    /// The equilibrium temperature at the latitude and the pressure.
    pub fn equilibrium(&self, lat: f64, p: f64) -> f64 {
        let (s, c) = lat.sin_cos();
        let pr = p / self.p0;
        let t =
            (315.0 - self.delta_t * s * s - self.delta_theta * pr.ln() * c * c) * pr.powf(KAPPA);
        t.max(self.t_min)
    }

    /// The rate of the friction at σ.
    pub fn friction(&self, sigma: f64) -> f64 {
        self.k_f * ((sigma - self.sigma_b) / (1.0 - self.sigma_b)).max(0.0)
    }

    /// The rate of the relaxation at the latitude and σ.
    pub fn relaxation(&self, lat: f64, sigma: f64) -> f64 {
        let w = ((sigma - self.sigma_b) / (1.0 - self.sigma_b)).max(0.0);
        self.k_a + (self.k_s - self.k_a) * w * lat.cos().powi(4)
    }

    /// Applies the forcing for a step of `dt`, with the implicit form of the
    /// relaxation.
    pub fn apply(&self, core: &mut Core, dt: f64) {
        let (n, ne, l) = (core.mesh.cells, core.mesh.edges, core.levels());
        let mut sigma = vec![0.0; l * n];
        for k in 0..l {
            for i in 0..n {
                let t = core.vert.terms(k, core.s.ps[i]);
                sigma[k * n + i] = (t.up + 0.5 * t.dp) / core.s.ps[i];
            }
        }
        let lat: Vec<f64> = (0..n)
            .map(|i| lat_lon(core.mesh.cell_center[i]).0)
            .collect();
        for k in 0..l {
            for i in 0..n {
                let s = sigma[k * n + i];
                let p = s * core.s.ps[i];
                let rate = self.relaxation(lat[i], s);
                let eq = self.equilibrium(lat[i], p);
                let t = &mut core.s.t[k * n + i];
                *t = (*t + dt * rate * eq) / (1.0 + dt * rate);
            }
            for e in 0..ne {
                let [c1, c2] = core.mesh.edge_cells[e];
                let s = 0.5 * (sigma[k * n + c1 as usize] + sigma[k * n + c2 as usize]);
                core.s.u[k * ne + e] /= 1.0 + dt * self.friction(s);
            }
        }
    }
}

impl Default for HeldSuarez {
    fn default() -> Self {
        HeldSuarez::new()
    }
}

/// The constants of the test of Jablonowski and Williamson (2006).
const U0: f64 = 35.0;
const ETA_0: f64 = 0.252;
const ETA_T: f64 = 0.2;
const T_0: f64 = 288.0;
const GAMMA: f64 = 0.005;
const DELTA_T: f64 = 4.8e5;
const GRAVITY: f64 = 9.80616;
const A: f64 = 6.371229e6;
const OMEGA: f64 = 7.292e-5;

fn eta_v(eta: f64) -> f64 {
    (eta - ETA_0) * PI / 2.0
}

fn mean_temperature(eta: f64) -> f64 {
    let t = T_0 * eta.powf(R * GAMMA / GRAVITY);
    if eta < ETA_T {
        t + DELTA_T * (ETA_T - eta).powi(5)
    } else {
        t
    }
}

/// The zonal wind of the balanced state.
pub fn jw_zonal_wind(lat: f64, eta: f64) -> f64 {
    U0 * eta_v(eta).cos().powf(1.5) * (2.0 * lat).sin().powi(2)
}

/// The temperature of the balanced state.
pub fn jw_temperature(lat: f64, eta: f64) -> f64 {
    let (s, c) = lat.sin_cos();
    let v = eta_v(eta);
    let first =
        (-2.0 * s.powi(6) * (c * c + 1.0 / 3.0) + 10.0 / 63.0) * 2.0 * U0 * v.cos().powf(1.5);
    let second = (8.0 / 5.0 * c.powi(3) * (s * s + 2.0 / 3.0) - PI / 4.0) * A * OMEGA;
    mean_temperature(eta) + 0.75 * eta * PI * U0 / R * v.sin() * v.cos().sqrt() * (first + second)
}

/// The geopotential of the balanced state.
pub fn jw_geopotential(lat: f64, eta: f64) -> f64 {
    let (s, c) = lat.sin_cos();
    let v = eta_v(eta);
    let e = R * GAMMA / GRAVITY;
    let mut mean = T_0 * GRAVITY / GAMMA * (1.0 - eta.powf(e));
    if eta < ETA_T {
        let t = ETA_T;
        mean -= R
            * DELTA_T
            * (((eta / t).ln() + 137.0 / 60.0) * t.powi(5) - 5.0 * t.powi(4) * eta
                + 5.0 * t.powi(3) * eta * eta
                - 10.0 / 3.0 * t * t * eta.powi(3)
                + 1.25 * t * eta.powi(4)
                - 0.2 * eta.powi(5));
    }
    let k = U0 * v.cos().powf(1.5);
    mean + k
        * ((-2.0 * s.powi(6) * (c * c + 1.0 / 3.0) + 10.0 / 63.0) * k
            + (8.0 / 5.0 * c.powi(3) * (s * s + 2.0 / 3.0) - PI / 4.0) * A * OMEGA)
}

/// The height of the ground of the test, as a geopotential at the cells.
pub fn jw_orography(mesh: &Mesh) -> Vec<f64> {
    (0..mesh.cells)
        .map(|i| jw_geopotential(lat_lon(mesh.cell_center[i]).0, 1.0))
        .collect()
}

/// The vector to the east at a unit vector.
fn east(x: Vector) -> Vector {
    normalize(cross([0.0, 0.0, 1.0], x))
}

/// The perturbation of the zonal wind of the test, in m/s.
pub fn jw_perturbation(lat: f64, lon: f64) -> f64 {
    let (lon_c, lat_c) = (PI / 9.0, 2.0 * PI / 9.0);
    let r = A
        * (lat_c.sin() * lat.sin() + lat_c.cos() * lat.cos() * (lon - lon_c).cos())
            .clamp(-1.0, 1.0)
            .acos();
    let rp = A / 10.0;
    1.0 * (-(r / rp).powi(2)).exp()
}

/// Sets the state of the test: the surface pressure of 1000 hPa, the wind,
/// and the temperature of the levels. The core must have the orography of
/// [`jw_orography`]. The levels are σ levels, because the surface pressure
/// is uniform. `q` is 0.
pub fn jw_initial(core: &mut Core, perturbed: bool) {
    let (n, ne, l) = (core.mesh.cells, core.mesh.edges, core.levels());
    core.s.ps.fill(1.0e5);
    let eta: Vec<f64> = (0..l)
        .map(|k| {
            let t = core.vert.terms(k, 1.0e5);
            (t.up + 0.5 * t.dp) / 1.0e5
        })
        .collect();
    for k in 0..l {
        for i in 0..n {
            let lat = lat_lon(core.mesh.cell_center[i]).0;
            core.s.t[k * n + i] = jw_temperature(lat, eta[k]);
        }
        for e in 0..ne {
            let m = core.mesh.edge_mid[e];
            let (lat, lon) = lat_lon(m);
            let mut u = jw_zonal_wind(lat, eta[k]);
            if perturbed {
                u += jw_perturbation(lat, lon);
            }
            core.s.u[k * ne + e] = dot(scale(east(m), u), core.mesh.edge_t[e]);
        }
    }
    core.s.q.fill(0.0);
}
