//! The zonal-mean circulation of tier 2: two isentropic layers under a rigid
//! lid, in the residual-mean form, on latitude bands. `docs/isotherm/SCIENCE.md`
//! gives the equations and their sources.

#![allow(clippy::needless_range_loop)]

use std::f64::consts::PI;

/// The latitude bands of the zonal model, of 2° each.
pub const BANDS: usize = 90;
/// The faces between the bands, without the poles.
const FACES: usize = BANDS - 1;

/// The values of the state in a flat list: `u1`, `u2`, `h2`, then `v_b`.
pub const STATE_LEN: usize = 4 * BANDS - 1;

/// The reference pressure that the time scales scale with, in Pa.
const P0_PA: f64 = 101_325.0;
/// The depth of the two layers on the Earth, in m.
const EARTH_DEPTH_M: f64 = 10_000.0;
/// The scale height of the air of the Earth, `R T₀ / g₀`, in m.
const EARTH_SCALE_HEIGHT_M: f64 = 287.053 * 288.15 / 9.80665;
/// The change of the depth of the lower layer with the temperature on the
/// Earth, in m/K.
const EARTH_SENSITIVITY: f64 = 140.0;
/// The time scale of the relaxation of the interface on the Earth, in s.
const RELAX_S: f64 = 5.0 * 86_400.0;
/// The friction of the lower layer over the sea, in 1/s.
const FRICTION_LOW: f64 = 1.0 / (2.0 * 86_400.0);
/// The damping of the upper layer, in 1/s.
const FRICTION_UP: f64 = 1.0 / (40.0 * 86_400.0);
/// The diffusion of momentum, in m²/s.
const VISCOSITY: f64 = 2.0e5;
/// The factor, the length, and the poleward drift of the Reynolds stress of
/// the closure.
const REYNOLDS_FACTOR: f64 = 4.0;
const REYNOLDS_LENGTH_M: f64 = 1.2e6;
const REYNOLDS_DRIFT: f64 = 0.0;
/// The largest wind that the time step allows for, in m/s.
const WIND_BOUND: f64 = 40.0;
/// The Courant number of the time step.
const COURANT: f64 = 0.45;

/// The constants of a planet that the zonal model needs.
#[derive(Clone, Copy, Debug)]
pub struct Planet {
    pub radius_m: f64,
    /// The rotation rate, in rad/s, with its sign.
    pub omega: f64,
    pub gravity: f64,
    pub surface_pressure_pa: f64,
    /// The gas constant of the air, in J/(kg K).
    pub gas_constant: f64,
    pub cp: f64,
    /// The lapse rate, in K/m.
    pub lapse: f64,
    /// The temperature that sets the depth of the layers, in K.
    pub reference_temperature_k: f64,
    /// The diffusivity of the eddies, north first, in m²/s, divided by
    /// `p_s / p₀`.
    pub eddy_diffusivity: [f64; 2],
}

/// The forcing of one step, for each band.
pub struct ZonalForcing<'a> {
    /// The zonal mean of the sea-level surface air temperature, in K.
    pub temperature_k: &'a [f64; BANDS],
    /// The share of land, from 0 to 1.
    pub land: &'a [f64; BANDS],
}

/// The outputs, for each band. All are zonal means.
#[derive(Clone, Debug)]
pub struct ZonalOutput {
    /// The east wind of the upper layer, in m/s.
    pub u1: [f64; BANDS],
    /// The east wind of the lower layer, in m/s.
    pub u2: [f64; BANDS],
    /// The north wind of the lower layer at the band centers, in m/s.
    pub v2: [f64; BANDS],
    /// The sea-level pressure less `p_s`, with an area mean of 0, in Pa.
    pub slp_pa: [f64; BANDS],
    /// The mass flux from the lower to the upper layer, in m/s.
    pub wstar: [f64; BANDS],
    /// `−∇·v₂` at the band centers, in 1/s.
    pub convergence: [f64; BANDS],
}

impl Default for ZonalOutput {
    fn default() -> ZonalOutput {
        ZonalOutput {
            u1: [0.0; BANDS],
            u2: [0.0; BANDS],
            v2: [0.0; BANDS],
            slp_pa: [0.0; BANDS],
            wstar: [0.0; BANDS],
            convergence: [0.0; BANDS],
        }
    }
}

/// The constants of the model.
#[derive(Clone, Copy, Debug)]
struct Params {
    radius: f64,
    gravity: f64,
    /// The depth of the two layers, in m.
    depth: f64,
    /// The change of the depth of the lower layer with the temperature, in
    /// m/K.
    sensitivity: f64,
    relax: f64,
    friction_low: f64,
    friction_up: f64,
    viscosity: f64,
    /// The diffusivity of the eddies in each hemisphere, north first.
    eddy: [f64; 2],
    gas_constant: f64,
    surface_pressure: f64,
    /// The mean temperature of the forcing, in K.
    theta0: f64,
    /// The reduced gravity, in m/s².
    reduced_gravity: f64,
    /// The density of the air at the surface, in kg/m³.
    density: f64,
}

impl Params {
    fn new(planet: &Planet) -> Params {
        let scale = planet.gas_constant * planet.reference_temperature_k
            / planet.gravity
            / EARTH_SCALE_HEIGHT_M;
        let depth = EARTH_DEPTH_M * scale;
        let sensitivity = EARTH_SENSITIVITY * depth / EARTH_DEPTH_M;
        let pressure = planet.surface_pressure_pa / P0_PA;
        let mut params = Params {
            radius: planet.radius_m,
            gravity: planet.gravity,
            depth,
            sensitivity,
            relax: RELAX_S * pressure,
            friction_low: FRICTION_LOW,
            friction_up: FRICTION_UP,
            viscosity: VISCOSITY,
            eddy: planet.eddy_diffusivity,
            gas_constant: planet.gas_constant,
            surface_pressure: planet.surface_pressure_pa,
            theta0: 0.0,
            reduced_gravity: 0.0,
            density: 0.0,
        };
        params.set_theta(planet.reference_temperature_k);
        params
    }

    /// Sets the mean temperature, and the reduced gravity and the density
    /// of the air with it.
    fn set_theta(&mut self, theta0: f64) {
        self.theta0 = theta0;
        self.reduced_gravity = self.gravity * self.depth / (theta0 * self.sensitivity);
        self.density = self.surface_pressure / (self.gas_constant * theta0);
    }

    /// The length of the longest sub-step, in s.
    fn longest_substep(&self) -> f64 {
        let dy = self.radius * PI / BANDS as f64;
        let c = (self.reduced_gravity * self.depth / 4.0).sqrt();
        COURANT * dy / (c + WIND_BOUND)
    }
}

/// The latitudes and the metrics of the bands.
struct Geometry {
    /// The centers of the bands and the faces between them, in rad.
    phi: [f64; BANDS],
    phi_face: [f64; FACES],
    cos: [f64; BANDS],
    cos_face: [f64; FACES],
    tan: [f64; BANDS],
    tan_face: [f64; FACES],
    /// The Coriolis parameter at the centers and the faces, in 1/s.
    f: [f64; BANDS],
    f_face: [f64; FACES],
    dphi: f64,
    /// The distance between two bands, in m.
    dy: f64,
}

impl Geometry {
    fn new(radius: f64, omega: f64) -> Geometry {
        let dphi = PI / BANDS as f64;
        let phi: [f64; BANDS] = std::array::from_fn(Zonal::band_lat);
        let phi_face: [f64; FACES] = std::array::from_fn(|k| -PI / 2.0 + (k + 1) as f64 * dphi);
        Geometry {
            cos: phi.map(f64::cos),
            cos_face: phi_face.map(f64::cos),
            tan: phi.map(f64::tan),
            tan_face: phi_face.map(f64::tan),
            f: phi.map(|p| 2.0 * omega * p.sin()),
            f_face: phi_face.map(|p| 2.0 * omega * p.sin()),
            phi,
            phi_face,
            dphi,
            dy: radius * dphi,
        }
    }
}

/// The prognostic state.
#[derive(Clone, Copy)]
struct State {
    u1: [f64; BANDS],
    u2: [f64; BANDS],
    /// The depth of the lower layer, in m.
    h2: [f64; BANDS],
    /// `v₂ − v₁` at the faces, in m/s.
    vb: [f64; FACES],
}

impl State {
    fn zero() -> State {
        State {
            u1: [0.0; BANDS],
            u2: [0.0; BANDS],
            h2: [0.0; BANDS],
            vb: [0.0; FACES],
        }
    }

    /// `a + c b`.
    fn plus(a: &State, c: f64, b: &State) -> State {
        let mut s = *a;
        s.add(c, b);
        s
    }

    /// `self += c b`.
    fn add(&mut self, c: f64, b: &State) {
        let pairs = [
            (&mut self.u1[..], &b.u1[..]),
            (&mut self.u2[..], &b.u2[..]),
            (&mut self.h2[..], &b.h2[..]),
            (&mut self.vb[..], &b.vb[..]),
        ];
        for (x, y) in pairs {
            for (x, y) in x.iter_mut().zip(y) {
                *x += c * y;
            }
        }
    }

    fn is_finite(&self) -> bool {
        [&self.u1[..], &self.u2[..], &self.h2[..], &self.vb[..]]
            .iter()
            .all(|v| v.iter().all(|x| x.is_finite()))
    }
}

/// `passes` passes of the 1-2-1 filter, with the end values repeated.
fn smooth(x: &mut [f64; BANDS], passes: usize) {
    for _ in 0..passes {
        let z = *x;
        for k in 0..BANDS {
            x[k] = 0.25 * z[k.saturating_sub(1)] + 0.5 * z[k] + 0.25 * z[(k + 1).min(BANDS - 1)];
        }
    }
}

/// The eddy force on each layer, in m/s². This is the only function that a
/// change of the closure touches.
///
/// The closure acts on the forcing `h2e` and not on the depth of the state.
/// A diffusion of the potential vorticity of each layer, with a diffusivity
/// that grows where the slope of the interface passes the criterion of
/// Phillips (1954), gives a form stress between the layers (Gent and
/// McWilliams 1990) and a Reynolds stress that carries the momentum into the
/// source region. The vertical integral of the force is 0.
fn eddy_forces(
    p: &Params,
    g: &Geometry,
    s: &State,
    h2e: &[f64; BANDS],
    out1: &mut [f64; BANDS],
    out2: &mut [f64; BANDS],
) {
    let dy = g.dy;
    let mut slope = [0.0; BANDS];
    for k in 1..BANDS - 1 {
        slope[k] = (h2e[k + 1] - h2e[k - 1]) / (2.0 * dy);
    }
    // `f ∂y h2e / (β h2e)`, with `f / β = a tan φ`.
    let mut shape = [0.0; BANDS];
    for k in 1..BANDS - 1 {
        let xi = p.radius * g.tan[k] * slope[k] / h2e[k];
        shape[k] = (xi.abs() - 1.0).clamp(0.0, 1.0);
    }
    smooth(&mut shape, 4);
    let mut stress = [0.0; BANDS];
    for k in 1..BANDS - 1 {
        let hemisphere = usize::from(g.phi[k] < 0.0);
        stress[k] = p.eddy[hemisphere] * shape[k] * g.f[k] * slope[k];
    }
    for k in 0..BANDS {
        out2[k] = stress[k] / s.h2[k];
        out1[k] = -stress[k] / (p.depth - s.h2[k]);
    }
    smooth(&mut stress, 6);
    // The vertically integrated flux of momentum at the faces.
    let mut flux = [0.0; FACES];
    let length = REYNOLDS_LENGTH_M;
    for k in 0..FACES {
        let sign = g.phi_face[k].signum();
        let mean = 0.5 * (stress[k] + stress[k + 1]);
        flux[k] = -REYNOLDS_FACTOR * length * length * (stress[k + 1] - stress[k]) / dy
            + REYNOLDS_DRIFT * length * mean * sign;
    }
    for k in 0..BANDS {
        let up = if k < FACES {
            g.cos_face[k].powi(2) * flux[k]
        } else {
            0.0
        };
        let down = if k > 0 {
            g.cos_face[k - 1].powi(2) * flux[k - 1]
        } else {
            0.0
        };
        let force = -(up - down) / (dy * g.cos[k].powi(2) * p.depth);
        out1[k] += force;
        out2[k] += force;
    }
}

/// The two-layer zonal-mean model.
pub struct Zonal {
    params: Params,
    geometry: Geometry,
    state: State,
    /// The forcing of the step: the depth of the lower layer that the
    /// relaxation aims at, and the friction of the lower layer.
    h2e: [f64; BANDS],
    friction_low: [f64; BANDS],
    output: ZonalOutput,
}

impl Zonal {
    /// The model at rest, with the interface at half of the depth.
    pub fn new(planet: &Planet) -> Zonal {
        let params = Params::new(planet);
        let mut state = State::zero();
        state.h2 = [0.5 * params.depth; BANDS];
        Zonal {
            params,
            geometry: Geometry::new(planet.radius_m, planet.omega),
            state,
            h2e: state.h2,
            friction_low: [params.friction_low; BANDS],
            output: ZonalOutput::default(),
        }
    }

    /// Sets the constants of the planet. The state stays.
    pub fn set_planet(&mut self, planet: &Planet) {
        let theta0 = self.params.theta0;
        self.params = Params::new(planet);
        self.params.set_theta(theta0);
    }

    /// The center of band `k`, in rad.
    pub fn band_lat(k: usize) -> f64 {
        -PI / 2.0 + (k as f64 + 0.5) * PI / BANDS as f64
    }

    /// The number of sub-steps of a step of `dt_s` seconds.
    pub fn substeps(&self, dt_s: f64) -> usize {
        ((dt_s / self.params.longest_substep()).ceil() as usize).max(1)
    }

    /// The depth of the two layers, in m.
    pub fn depth_m(&self) -> f64 {
        self.params.depth
    }

    /// The change of the depth of the lower layer with the temperature, in
    /// m/K.
    pub fn sensitivity(&self) -> f64 {
        self.params.sensitivity
    }

    /// The reduced gravity of the last forcing, in m/s².
    pub fn reduced_gravity(&self) -> f64 {
        self.params.reduced_gravity
    }

    /// The density of the air at the surface of the last forcing, in kg/m³.
    pub fn density(&self) -> f64 {
        self.params.density
    }

    /// The friction of the lower layer over the sea, in 1/s.
    pub fn friction_sea(&self) -> f64 {
        self.params.friction_low
    }

    /// The damping of the upper layer, in 1/s.
    pub fn friction_up(&self) -> f64 {
        self.params.friction_up
    }

    /// Sets the forcing: the mean temperature, the depth that the interface
    /// relaxes to, and the friction.
    fn prepare(&mut self, forcing: &ZonalForcing) {
        let g = &self.geometry;
        let (mut sum, mut weight) = (0.0, 0.0);
        for k in 0..BANDS {
            sum += forcing.temperature_k[k] * g.cos[k];
            weight += g.cos[k];
        }
        let mean = sum / weight;
        self.params.set_theta(mean);
        let p = &self.params;
        for k in 0..BANDS {
            let x = -p.sensitivity * (forcing.temperature_k[k] - mean);
            self.h2e[k] = (0.5 * p.depth + x).clamp(0.1 * p.depth, 0.9 * p.depth);
            self.friction_low[k] = p.friction_low * (1.0 + forcing.land[k]);
        }
    }

    /// Advances the state by `dt_s` seconds with a fixed forcing.
    pub fn step(&mut self, forcing: &ZonalForcing, dt_s: f64) {
        self.prepare(forcing);
        let n = self.substeps(dt_s);
        self.run(dt_s / n as f64, n);
        self.diagnose();
    }

    /// Runs `days` with a fixed forcing, from the depth that the forcing
    /// asks for.
    pub fn spin_up(&mut self, forcing: &ZonalForcing, days: f64) {
        self.prepare(forcing);
        self.state.h2 = self.h2e;
        let dt = days * 86_400.0;
        let n = self.substeps(dt);
        self.run(dt / n as f64, n);
        self.diagnose();
    }

    /// `n` sub-steps of `h` seconds, each a three-stage Runge-Kutta step
    /// that keeps the total variation (Shu and Osher 1988).
    fn run(&mut self, h: f64, n: usize) {
        let (lo, hi) = (0.02 * self.params.depth, 0.98 * self.params.depth);
        let (mut k1, mut k2, mut k3) = (State::zero(), State::zero(), State::zero());
        for _ in 0..n {
            let s = self.state;
            self.tendency(&s, &mut k1, None);
            let s1 = State::plus(&s, h, &k1);
            self.tendency(&s1, &mut k2, None);
            let mut s2 = State::plus(&s, 0.25 * h, &k1);
            s2.add(0.25 * h, &k2);
            self.tendency(&s2, &mut k3, None);
            let mut next = State::plus(&s, h / 6.0, &k1);
            next.add(h / 6.0, &k2);
            next.add(4.0 * h / 6.0, &k3);
            for x in &mut next.h2 {
                *x = x.clamp(lo, hi);
            }
            self.state = next;
        }
    }

    /// Sets the outputs from the state.
    fn diagnose(&mut self) {
        let s = self.state;
        let mut scratch = State::zero();
        let mut output = ZonalOutput::default();
        self.tendency(&s, &mut scratch, Some(&mut output));
        output.u1 = s.u1;
        output.u2 = s.u2;
        self.output = output;
    }

    /// The tendency of the state `s`. With `diagnostics`, also sets the
    /// winds `v2`, the pressure, the mass flux, and the convergence.
    fn tendency(&self, s: &State, out: &mut State, diagnostics: Option<&mut ZonalOutput>) {
        let (p, g) = (&self.params, &self.geometry);
        let dy = g.dy;
        let a = p.radius;
        let depth = p.depth;
        let mut v1f = [0.0; FACES];
        let mut v2f = [0.0; FACES];
        let mut h2f = [0.0; FACES];
        for k in 0..FACES {
            h2f[k] = 0.5 * (s.h2[k] + s.h2[k + 1]);
            v2f[k] = (depth - h2f[k]) * s.vb[k] / depth;
            v1f[k] = -h2f[k] * s.vb[k] / depth;
        }
        // The relative vorticity at the faces.
        let vorticity = |u: &[f64; BANDS], k: usize| -> f64 {
            -(u[k + 1] * g.cos[k + 1] - u[k] * g.cos[k]) / (a * g.cos_face[k] * g.dphi)
        };
        let mut z1 = [0.0; FACES];
        let mut z2 = [0.0; FACES];
        for k in 0..FACES {
            z1[k] = vorticity(&s.u1, k);
            z2[k] = vorticity(&s.u2, k);
        }
        let (mut e1, mut e2) = ([0.0; BANDS], [0.0; BANDS]);
        eddy_forces(p, g, s, &self.h2e, &mut e1, &mut e2);
        // The mass that heating moves from the lower to the upper layer.
        let wstar: [f64; BANDS] = std::array::from_fn(|k| (s.h2[k] - self.h2e[k]) / p.relax);
        for k in 0..BANDS {
            let fin = if k > 0 {
                g.cos_face[k - 1] * h2f[k - 1] * v2f[k - 1]
            } else {
                0.0
            };
            let fout = if k < FACES {
                g.cos_face[k] * h2f[k] * v2f[k]
            } else {
                0.0
            };
            out.h2[k] = -(fout - fin) / (a * g.cos[k] * g.dphi) - wstar[k];
        }
        let diffusion = |u: &[f64; BANDS], k: usize| -> f64 {
            let up = if k < BANDS - 1 {
                g.cos_face[k] * (u[k + 1] - u[k])
            } else {
                0.0
            };
            let down = if k > 0 {
                g.cos_face[k - 1] * (u[k] - u[k - 1])
            } else {
                0.0
            };
            (up - down) / (dy * dy * g.cos[k]) - u[k] / (a * a * g.cos[k] * g.cos[k])
        };
        for k in 0..BANDS {
            let (mut c1, mut c2, mut n) = (0.0, 0.0, 0.0);
            if k > 0 {
                c1 += (g.f_face[k - 1] + z1[k - 1]) * v1f[k - 1];
                c2 += (g.f_face[k - 1] + z2[k - 1]) * v2f[k - 1];
                n += 1.0;
            }
            if k < FACES {
                c1 += (g.f_face[k] + z1[k]) * v1f[k];
                c2 += (g.f_face[k] + z2[k]) * v2f[k];
                n += 1.0;
            }
            let h1 = depth - s.h2[k];
            let w = wstar[k];
            // The mass that crosses the interface carries the momentum of
            // the layer that it leaves.
            let (x1, x2) = if w > 0.0 {
                (w / h1 * (s.u2[k] - s.u1[k]), 0.0)
            } else {
                (0.0, -w / s.h2[k] * (s.u1[k] - s.u2[k]))
            };
            out.u1[k] =
                c1 / n + e1[k] + x1 - p.friction_up * s.u1[k] + p.viscosity * diffusion(&s.u1, k);
            out.u2[k] = c2 / n + e2[k] + x2 - self.friction_low[k] * s.u2[k]
                + p.viscosity * diffusion(&s.u2, k);
        }
        // The shear of the meridional wind, and the pressure gradient of
        // the lid.
        let mut lid_slope = [0.0; FACES];
        for k in 0..FACES {
            let f = g.f_face[k];
            let u1 = 0.5 * (s.u1[k] + s.u1[k + 1]);
            let u2 = 0.5 * (s.u2[k] + s.u2[k + 1]);
            let friction = 0.5 * (self.friction_low[k] + self.friction_low[k + 1]);
            let r1 = -(f + u1 * g.tan_face[k] / a) * u1 - p.friction_up * v1f[k];
            let r2 = -(f + u2 * g.tan_face[k] / a) * u2 - friction * v2f[k];
            let h2y = (s.h2[k + 1] - s.h2[k]) / dy;
            let lap = if k > 0 && k < FACES - 1 {
                (s.vb[k + 1] - 2.0 * s.vb[k] + s.vb[k - 1]) / (dy * dy)
            } else {
                0.0
            };
            out.vb[k] = r2 - r1 - p.reduced_gravity * h2y + p.viscosity * lap;
            lid_slope[k] =
                ((depth - h2f[k]) * r1 + h2f[k] * (r2 - p.reduced_gravity * h2y)) / depth;
        }
        let Some(output) = diagnostics else {
            return;
        };
        // The pressure at sea level: the pressure of the lid and the
        // weight of the lower layer, without its area mean.
        let mut lid = [0.0; BANDS];
        for k in 0..FACES {
            lid[k + 1] = lid[k] + p.density * lid_slope[k] * dy;
        }
        let (mut sum, mut weight) = (0.0, 0.0);
        for k in 0..BANDS {
            output.slp_pa[k] = lid[k] + p.density * p.reduced_gravity * (s.h2[k] - 0.5 * depth);
            sum += output.slp_pa[k] * g.cos[k];
            weight += g.cos[k];
        }
        for k in 0..BANDS {
            output.slp_pa[k] -= sum / weight;
            output.wstar[k] = wstar[k];
            let below = if k > 0 { v2f[k - 1] } else { 0.0 };
            let above = if k < FACES { v2f[k] } else { 0.0 };
            output.v2[k] = 0.5 * (below + above);
            let fin = if k > 0 {
                g.cos_face[k - 1] * v2f[k - 1]
            } else {
                0.0
            };
            let fout = if k < FACES {
                g.cos_face[k] * v2f[k]
            } else {
                0.0
            };
            output.convergence[k] = -(fout - fin) / (a * g.cos[k] * g.dphi);
        }
    }

    /// The outputs of the last step or spin-up.
    pub fn output(&self) -> &ZonalOutput {
        &self.output
    }

    /// The state as a flat list of [`STATE_LEN`] values.
    pub fn state(&self) -> Vec<f64> {
        let s = &self.state;
        [&s.u1[..], &s.u2[..], &s.h2[..], &s.vb[..]].concat()
    }

    /// Sets the state from a flat list, and the outputs with it.
    pub fn set_state(&mut self, state: &[f64]) -> Result<(), String> {
        if state.len() != STATE_LEN {
            return Err(format!(
                "The zonal state has {} values, not {STATE_LEN}.",
                state.len()
            ));
        }
        if !state.iter().all(|x| x.is_finite()) {
            return Err("The zonal state is not finite.".to_owned());
        }
        let (u1, rest) = state.split_at(BANDS);
        let (u2, rest) = rest.split_at(BANDS);
        let (h2, vb) = rest.split_at(BANDS);
        self.state.u1.copy_from_slice(u1);
        self.state.u2.copy_from_slice(u2);
        self.state.h2.copy_from_slice(h2);
        self.state.vb.copy_from_slice(vb);
        Ok(())
    }

    /// True if the state is finite.
    pub fn is_healthy(&self) -> bool {
        self.state.is_finite()
    }

    pub fn heap_bytes(&self) -> u64 {
        0
    }

    /// The bytes of the model, which it keeps inline.
    pub fn bytes() -> u64 {
        size_of::<Zonal>() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eddy_force_conserves_momentum() {
        let planet = Planet {
            radius_m: 6.371e6,
            omega: 7.292e-5,
            gravity: 9.80665,
            surface_pressure_pa: 101_325.0,
            gas_constant: 287.053,
            cp: 1004.0,
            lapse: 0.0065,
            reference_temperature_k: 288.15,
            eddy_diffusivity: [1.2e6, 0.7e6],
        };
        let p = Params::new(&planet);
        let g = Geometry::new(planet.radius_m, planet.omega);
        let mut seed = 7_u64;
        let mut random = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for _ in 0..5 {
            let mut s = State::zero();
            let h2e: [f64; BANDS] = std::array::from_fn(|_| p.depth * (0.15 + 0.7 * random()));
            for k in 0..BANDS {
                s.h2[k] = p.depth * (0.1 + 0.8 * random());
            }
            let (mut e1, mut e2) = ([0.0; BANDS], [0.0; BANDS]);
            eddy_forces(&p, &g, &s, &h2e, &mut e1, &mut e2);
            let (mut sum, mut size) = (0.0, 0.0);
            for k in 0..BANDS {
                let force = ((p.depth - s.h2[k]) * e1[k] + s.h2[k] * e2[k]) * g.cos[k].powi(2);
                sum += force;
                size += (e1[k].abs() * p.depth) * g.cos[k].powi(2);
            }
            assert!(size > 0.0 && sum.abs() < 1e-12 * size, "{}", sum / size);
        }
    }
}
