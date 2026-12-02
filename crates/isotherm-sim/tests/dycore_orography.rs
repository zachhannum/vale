//! The 3D core at rest over orography: the pressure force over the slopes
//! of the hybrid levels, and the stability of the implicit step over high
//! ground.

use isotherm_sim::atmos::Atmosphere;
use isotherm_sim::dycore::cases::lat_lon;
use isotherm_sim::dycore::step::{Core, Params};
use isotherm_sim::dycore::vertical::{CP, Levels, R, Reference, ln_full};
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

/// The standard atmosphere at rest on flat ground, with the frictional
/// heating of the atmosphere, and a heating of the top two levels over a
/// patch at the equator.
fn top_heating_core(n: usize, sponge: Option<f64>) -> Core {
    let grid = Grid::new(n);
    let params = Params {
        threads: 4,
        sponge,
        heating: true,
        ..Params::earth()
    };
    let cells = grid.len();
    let mut c = Core::new(&grid, Levels::plan(16, P0), params, vec![0.0; cells]);
    c.reference = Some(standard_reference());
    let cells = c.mesh.cells;
    for i in 0..cells {
        c.s.ps[i] = P0;
        for k in 0..16 {
            let p = ln_full(&c.vert.terms(k, P0)).exp();
            c.s.t[k * cells + i] = STANDARD.t(p);
        }
    }
    // The sun stands over the equator at 80° E.
    let sun = [1.4_f64.cos(), 1.4_f64.sin(), 0.0];
    let mu: Vec<f64> = (0..cells)
        .map(|i| dot(c.mesh.cell_center[i], sun).max(0.0))
        .collect();
    let p = c.physics_mut();
    for (i, mu) in mu.into_iter().enumerate() {
        p.t[i] = 3.4 / DAY * mu;
        p.t[cells + i] = 1.1 / DAY * mu;
    }
    c
}

/// The energy that the heating `q` in K/s of the top two levels adds in
/// one step of `dt`.
fn heating_input(c: &Core, q: &[f64], dt: f64) -> f64 {
    let (n, a) = (c.mesh.cells, c.params.a);
    let dp = c.dp();
    let mut sum = 0.0;
    for x in 0..2 * n {
        let m = c.mesh.cell_area[x % n] * a * a * dp[x] / c.params.gravity;
        sum += m * CP * q[x] * dt;
    }
    sum
}

/// The largest wind over `days`. It prints the place where the wind first
/// passes 30 m/s, and stops at 1,000 m/s.
/// It adds the energy of the heating `q` to `input`.
fn run_top(c: &mut Core, q: &[f64], input: &mut f64, days: f64, dt: f64, what: &str) -> f64 {
    let steps = (days * DAY / dt).round() as usize;
    let every = (DAY / dt).round() as usize;
    let mut most: f64 = 0.0;
    let mut told = false;
    for s in 1..=steps {
        *input += heating_input(c, q, dt);
        c.step(dt);
        let (w, k, lat, lon, _) = worst(c);
        let alarm = w > 30.0 || w.is_nan();
        if (alarm && !told) || s % every == 0 {
            told |= alarm;
            println!(
                "{what} step {s} ({:.2} d): max wind {w:.2e} at level {k}, {lat:.1}, {lon:.1}",
                s as f64 * dt / DAY
            );
        }
        most = if w.is_nan() { w } else { most.max(w) };
        if w.is_nan() || w > 1e3 {
            return f64::NAN;
        }
    }
    most
}

/// A heating of the day side of up to 3.4 K/day in the top level and
/// 1.1 K/day in the next, with no cooling, drives a wind of a few m/s for
/// 5 days, and the energy of the air grows by the energy of the heating.
#[test]
fn a_heating_of_the_top_levels_drives_a_modest_wind() {
    let (wind, gain, input) = top_heating(16, Some(DAY), 1.0, 5.0, 1200.0);
    assert!(wind < 15.0, "{wind}");
    assert!((gain / input - 1.0).abs() < 1e-3, "{gain} against {input}");
}

/// The case of the test above with the face size `N`, the sponge time
/// `SPONGE` in days (0 for none), the factor `AMP` of the heating, `DAYS`
/// and the step `DT` from the environment.
#[test]
#[ignore = "manual"]
fn manual_top_heating() {
    let env = |k: &str, d: f64| {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let sp = env("SPONGE", 1.0);
    top_heating(
        env("N", 16.0) as usize,
        (sp > 0.0).then_some(sp * DAY),
        env("AMP", 1.0),
        env("DAYS", 5.0),
        env("DT", 1200.0),
    );
}

/// The largest wind, the energy gain and the energy of the heating of a run
/// of [`top_heating_core`] with the heating times `amp`.
fn top_heating(n: usize, sponge: Option<f64>, amp: f64, days: f64, dt: f64) -> (f64, f64, f64) {
    let mut c = top_heating_core(n, sponge);
    for x in c.physics_mut().t.iter_mut() {
        *x *= amp;
    }
    let q = c.physics_mut().t.clone();
    let e0 = c.energy().total;
    let mut input = 0.0;
    let wind = run_top(&mut c, &q, &mut input, days, dt, "top heating");
    let gain = c.energy().total - e0;
    println!("energy gain {gain:.5e} J, heating {input:.5e} J");
    (wind, gain, input)
}
