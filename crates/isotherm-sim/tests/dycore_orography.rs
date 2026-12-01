//! The 3D core at rest over orography: the pressure force over the slopes
//! of the hybrid levels, and the stability of the implicit step over high
//! ground.

use isotherm_sim::atmos::Atmosphere;
use isotherm_sim::dycore::cases::lat_lon;
use isotherm_sim::dycore::step::{Core, Params};
use isotherm_sim::dycore::vertical::{Levels, R, Reference, ln_full};
use isotherm_sim::grid::dot;
use isotherm_sim::{Grid, Setup};

const P0: f64 = 1.0e5;
const DAY: f64 = 86400.0;
const G: f64 = 9.80616;

/// The geopotential of mountains `(lat, lon, height in m, radius in rad)`.
fn mountains(grid: &Grid, peaks: &[(f64, f64, f64, f64)]) -> Vec<f64> {
    (0..grid.len())
        .map(|i| {
            let (lat, lon) = lat_lon(grid.center(i));
            peaks
                .iter()
                .map(|&(la, lo, h, r)| {
                    let c = (la.sin() * lat.sin() + la.cos() * lat.cos() * (lon - lo).cos())
                        .clamp(-1.0, 1.0)
                        .acos();
                    G * h * (-(c / r).powi(2)).exp()
                })
                .sum()
        })
        .collect()
}

/// The Earth's geopotential of the ground on the core grid `n` of the
/// coupled model, smoothed as there.
fn earth_orography(n: usize) -> Vec<f64> {
    let world = isotherm_import::earth().unwrap();
    let grid = Grid::new(2 * n);
    let setup = Setup::new(&world, &grid, isotherm_sim::Params::earth());
    let atm = Atmosphere::with_core(&grid, &setup, n);
    atm.core.phis.clone()
}

/// A temperature profile of the pressure: `t0` at `P0`, falling by `lapse`
/// K/m to `t_top`.
#[derive(Clone, Copy)]
struct Profile {
    t0: f64,
    lapse: f64,
    t_top: f64,
}

impl Profile {
    fn c(&self) -> f64 {
        R * self.lapse / G
    }
    fn t(&self, p: f64) -> f64 {
        (self.t0 * (p / P0).powf(self.c())).max(self.t_top)
    }
    /// The pressure where the geopotential is `phi`, in the troposphere.
    fn p_of(&self, phi: f64) -> f64 {
        P0 * (1.0 - self.lapse * phi / (G * self.t0)).powf(1.0 / self.c())
    }
}

/// A core at rest on the levels of the plan with the surface pressure and
/// the temperature of `profile` over `phis`.
fn rest_core(n: usize, phis: Vec<f64>, profile: Profile) -> Core {
    let grid = Grid::new(n);
    let params = Params {
        threads: 4,
        ..Params::earth()
    };
    let mut c = Core::new(&grid, Levels::plan(16, P0), params, phis.clone());
    let cells = c.mesh.cells;
    for (i, &phi) in phis.iter().enumerate() {
        let ps = profile.p_of(phi);
        c.s.ps[i] = ps;
        for k in 0..16 {
            let p = ln_full(&c.vert.terms(k, ps)).exp();
            c.s.t[k * cells + i] = profile.t(p);
        }
    }
    c
}

/// The largest wind, its level, and the latitude, longitude in degrees and
/// height of the ground in m at its cell.
fn worst(c: &Core) -> (f64, usize, f64, f64, f64) {
    let mut best = (0.0, 0, 0.0, 0.0, 0.0);
    for k in 0..c.levels() {
        for (i, v) in c.wind(k).iter().enumerate() {
            let s = dot(*v, *v).sqrt();
            if s > best.0 || s.is_nan() {
                let (lat, lon) = lat_lon(c.mesh.cell_center[i]);
                best = (s, k, lat.to_degrees(), lon.to_degrees(), c.phis[i] / G);
            }
        }
    }
    best
}

/// The largest wind at the end of each day of `days`.
fn run(c: &mut Core, days: f64, dt: f64, what: &str) -> f64 {
    let steps = (days * DAY / dt).round() as usize;
    let every = (DAY / dt).round() as usize;
    let mut most: f64 = 0.0;
    for s in 1..=steps {
        c.step(dt);
        if s % every == 0 {
            let (w, k, lat, lon, h) = worst(c);
            println!(
                "{what} day {:.0}: max wind {w:.2e} at level {k}, {lat:.0}, {lon:.0}, ground {h:.0} m",
                s as f64 * dt / DAY
            );
            most = if w.is_nan() { w } else { most.max(w) };
        }
    }
    most
}

fn isothermal_core(n: usize, phis: Vec<f64>, t: f64) -> Core {
    let profile = Profile {
        t0: t,
        lapse: 1e-9,
        t_top: t,
    };
    let mut c = rest_core(n, phis.clone(), profile);
    for (ps, &phi) in c.s.ps.iter_mut().zip(&phis) {
        *ps = P0 * (-phi / (R * t)).exp();
    }
    c.s.t.fill(t);
    c
}

/// The standard atmosphere.
const STANDARD: Profile = Profile {
    t0: 288.0,
    lapse: 0.0065,
    t_top: 216.65,
};

fn standard_reference() -> Reference {
    Reference::lapse(STANDARD.t0, P0, STANDARD.lapse, G, STANDARD.t_top)
}

/// An isothermal atmosphere at rest over a steep mountain of 3,500 m stays
/// at rest: the geopotential and the pressure term of the force cancel at
/// each edge. What remains is the tolerance of the solves of the modes.
#[test]
fn an_isothermal_rest_state_over_a_steep_mountain_stays_at_rest() {
    let n = 16;
    let phis = mountains(&Grid::new(n), &[(0.5, 1.0, 3500.0, 0.12)]);
    let mut c = isothermal_core(n, phis, 280.0);
    let wind = run(&mut c, 5.0, 2400.0, "isothermal");
    assert!(wind < 5e-3, "{wind}");
}

/// An isothermal atmosphere at rest over the Tibetan plateau of the core of
/// 32 stays stable and at rest.
#[test]
fn an_isothermal_rest_state_over_the_earth_is_stable() {
    let mut c = isothermal_core(32, earth_orography(32), 280.0);
    let wind = run(&mut c, 3.0, 1200.0, "isothermal earth");
    assert!(wind < 5e-3, "{wind}");
}

/// The standard atmosphere at rest over the smoothed orography of the Earth
/// at cs32 stays at rest for 10 days with the standard atmosphere as the
/// reference profile of the pressure force.
#[test]
fn the_standard_atmosphere_at_rest_over_the_earth_stays_at_rest() {
    let mut c = rest_core(32, earth_orography(32), STANDARD);
    c.reference = Some(standard_reference());
    let wind = run(&mut c, 10.0, 1200.0, "standard");
    assert!(wind < 0.02, "{wind}");
}

/// An atmosphere at rest 10 K colder than the reference profile, over the
/// smoothed orography of the Earth at cs32 for 10 days. The wind that
/// remains comes from the vertical discretization of the deviation from the
/// reference, largest at the tropopause.
#[test]
fn a_cold_atmosphere_at_rest_over_the_earth_keeps_a_small_wind() {
    let cold = Profile {
        t0: 278.0,
        ..STANDARD
    };
    let mut c = rest_core(32, earth_orography(32), cold);
    c.reference = Some(standard_reference());
    let wind = run(&mut c, 10.0, 1200.0, "cold");
    assert!(wind < 3.0, "{wind}");
}

/// The standard atmosphere with the isothermal reference at `t_ref`.
#[test]
#[ignore = "manual"]
fn manual_standard_atmosphere_over_the_earth_with_the_isothermal_reference() {
    let mut c = rest_core(32, earth_orography(32), STANDARD);
    run(&mut c, 10.0, 1200.0, "isothermal reference");
}
