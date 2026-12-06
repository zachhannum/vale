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
/// The speed of the convective plumes, in m/s (Stull 1988).
const CONVECTIVE_SPEED: f64 = 1.0;
/// The friction of the lower layer over the sea, in 1/s, and the factor of
/// a band of land.
const FRICTION_LOW: f64 = 1.0 / (4.0 * 86_400.0);
const FRICTION_LAND_FACTOR: f64 = 4.0;
/// The damping of the upper layer, in 1/s.
const FRICTION_UP: f64 = 0.0;
/// The diffusion of momentum, in m²/s.
const VISCOSITY: f64 = 2.0e5;
/// The diffusion of the meridional wind, in m²/s. A smaller value lets waves
/// of the size of the grid grow near the pole of a fast rotator.
const VISCOSITY_V: f64 = 1.0e6;

/// The loop switch of the meridional viscosity.
fn viscosity_v() -> f64 {
    static V: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *V.get_or_init(|| {
        std::env::var("ISOTHERM_VISC_V")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(VISCOSITY_V)
    })
}
/// The largest deformation radius, as a share of the radius of the planet.
const RADIUS_MAX_SHARE: f64 = 0.33;
/// The largest distance of the breaking toward the equator, as a share of
/// the distance from the source to the equator.
const BREAK_SPAN: f64 = 0.8;
/// The largest mixing length, in deformation radii at 45°.
const MIXING_MAX: f64 = 1.6;
/// The width of the breaking of the Rossby waves, in distances of the
/// breaking.
const BREAK_WIDTH: f64 = 0.5;

/// The constants of the eddy closure that no source gives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Closure {
    /// The diffusivity of the thickness at 45° of the Earth over the
    /// diffusivity of moist static energy of the energy balance.
    pub eddy_factor: f64,
    /// The width of the smoothing of the interface, in deformation radii.
    pub smooth_width: f64,
    /// The distance at which the Rossby waves break, in deformation radii
    /// of the source.
    pub break_distance: f64,
}

impl Closure {
    pub const EARTH: Closure = Closure {
        eddy_factor: 3.0,
        smooth_width: 1.4,
        break_distance: 3.5,
    };
}
/// The share of the wave activity that breaks poleward of the source.
const BREAK_POLEWARD: f64 = 0.2;
/// The speed of the internal wave of the Earth, `sqrt(g H² / (4 θ₀ s))`, in
/// m/s, and its Coriolis parameter at 45°, in 1/s.
const EARTH_WAVE_SPEED: f64 = 77.96;
const EARTH_F45: f64 = 2.0 * 7.292e-5 * std::f64::consts::FRAC_1_SQRT_2;
/// The depth of the boundary layer, as a share of the depth of the layers.
const BOUNDARY_SHARE: f64 = 0.15;
/// The smallest wind that the time step allows for, in m/s, and the margin
/// on the fastest wind of the state.
const WIND_FLOOR: f64 = 20.0;
const WIND_MARGIN: f64 = 1.25;
/// The Courant number of the time step.
const COURANT: f64 = 0.45;
/// The largest product of the sub-step with the Coriolis parameter, and
/// with a rate of damping. The three-stage Runge-Kutta step is stable to
/// √3 on the imaginary axis and to 2.5 on the negative real axis.
const INERTIAL_LIMIT: f64 = 1.2;
const DAMPING_LIMIT: f64 = 1.5;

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
    /// The diffusivity of the eddies on the Earth, north first, in m²/s.
    /// The model scales it with the deformation radius at 45°.
    pub eddy_diffusivity: [f64; 2],
    pub closure: Closure,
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
    /// The north wind at 10 m, in m/s: the Eulerian mean flux of the lower
    /// layer in the depth of the boundary layer.
    pub v_surface: [f64; BANDS],
    /// The sea-level pressure less `p_s`, with an area mean of 0, in Pa.
    pub slp_pa: [f64; BANDS],
    /// The mass flux from the lower to the upper layer, in m/s.
    pub wstar: [f64; BANDS],
    /// `−∇·v₂` at the band centers, in 1/s.
    pub convergence: [f64; BANDS],
    /// R15 loop: the vertical integral of the eddy flux of potential
    /// vorticity, and the form stress, in m²/s².
    pub eddy_flux: [f64; BANDS],
    pub eddy_stress: [f64; BANDS],
}

impl Default for ZonalOutput {
    fn default() -> ZonalOutput {
        ZonalOutput {
            u1: [0.0; BANDS],
            u2: [0.0; BANDS],
            v2: [0.0; BANDS],
            v_surface: [0.0; BANDS],
            slp_pa: [0.0; BANDS],
            wstar: [0.0; BANDS],
            convergence: [0.0; BANDS],
            eddy_flux: [0.0; BANDS],
            eddy_stress: [0.0; BANDS],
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
    closure: Closure,
    gas_constant: f64,
    surface_pressure: f64,
    /// The mean temperature of the forcing, in K.
    theta0: f64,
    /// The reduced gravity, in m/s².
    reduced_gravity: f64,
    /// The density of the air at the surface, in kg/m³.
    density: f64,
    /// R15 loop: the heat capacity of the air, in J/(kg K).
    cp: f64,
}

/// R15 loop: the mass-weighted mean temperature of a saturated moist
/// adiabat from the sea-level temperature `t_s` through the depth of the
/// layers, in K. The lapse rate is the pseudo-adiabatic one (Emanuel 1994,
/// Eq. 4.7.3), with the saturation pressure of Bolton (1980) over water.
fn moist_mean(p: &Params, t_s: f64) -> f64 {
    const LATENT: f64 = 2.501e6;
    const EPSILON: f64 = 0.622;
    let n = 40;
    let dz = p.depth / n as f64;
    let (mut t, mut pr) = (t_s, p.surface_pressure);
    let (mut sum, mut weight) = (0.0, 0.0);
    for _ in 0..n {
        let tc = t - 273.15;
        let es = 611.2 * (17.67 * tc / (tc + 243.5)).exp();
        let qs = EPSILON * es / (pr - (1.0 - EPSILON) * es).max(es);
        let lapse = p.gravity * (1.0 + LATENT * qs / (p.gas_constant * t))
            / (p.cp + LATENT * LATENT * qs * EPSILON / (p.gas_constant * t * t));
        // The mass of the slab is its pressure drop.
        let dp = pr * p.gravity * dz / (p.gas_constant * t);
        sum += (t - 0.5 * lapse * dz) * dp;
        weight += dp;
        t -= lapse * dz;
        pr -= dp;
    }
    sum / weight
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
            // A thin air follows the ground no faster than convection carries
            // heat through the depth of the layers.
            relax: (RELAX_S * pressure).max(depth / CONVECTIVE_SPEED),
            // The drag on a column, `ρ_s C_D |v| u`, over its mass, `p_s / g`,
            // does not depend on `p_s`.
            friction_low: FRICTION_LOW,
            friction_up: FRICTION_UP,
            viscosity: VISCOSITY,
            eddy: planet.eddy_diffusivity,
            closure: planet.closure,
            gas_constant: planet.gas_constant,
            surface_pressure: planet.surface_pressure_pa,
            theta0: 0.0,
            reduced_gravity: 0.0,
            density: 0.0,
            cp: planet.cp,
        };
        params.set_theta(planet.reference_temperature_k);
        // The eddy diffusivity is a mixing length times an eddy velocity
        // (Stone 1972; Held and Larichev 1996), with no direct dependence on
        // the mass of the air. The mixing length is the deformation radius
        // at 45°. The thermal wind, which sets the eddy velocity, enters
        // through the slope of the interface.
        let f45 = 2.0 * planet.omega.abs() * std::f64::consts::FRAC_1_SQRT_2;
        let radius45 = (params.wave_speed() / f45).min(RADIUS_MAX_SHARE * planet.radius_m);
        let earth45 = EARTH_WAVE_SPEED / EARTH_F45;
        params.eddy = planet.eddy_diffusivity.map(|d| d * radius45 / earth45);
        params
    }

    /// Sets the mean temperature, and the reduced gravity and the density
    /// of the air with it.
    fn set_theta(&mut self, theta0: f64) {
        self.theta0 = theta0;
        self.reduced_gravity = self.gravity * self.depth / (theta0 * self.sensitivity);
        self.density = self.surface_pressure / (self.gas_constant * theta0);
    }

    /// The speed of the internal gravity wave of the two layers, in m/s.
    fn wave_speed(&self) -> f64 {
        (self.reduced_gravity * self.depth / 4.0).sqrt()
    }

    /// The length of the longest sub-step, in s, for the fastest wind
    /// `wind`, the largest Coriolis parameter `f`, and the largest rate of
    /// damping `rate`.
    fn longest_substep(&self, wind: f64, f: f64, rate: f64) -> f64 {
        let dy = self.radius * PI / BANDS as f64;
        let wind = (WIND_MARGIN * wind).max(WIND_FLOOR);
        let advection = COURANT * dy / (self.wave_speed() + wind);
        advection
            .min(INERTIAL_LIMIT / f.max(1e-30))
            .min(DAMPING_LIMIT / rate.max(1e-30))
    }
}

/// The latitudes and the metrics of the bands.
struct Geometry {
    /// The centers of the bands and the faces between them, in rad.
    phi: [f64; BANDS],
    cos: [f64; BANDS],
    cos_face: [f64; FACES],
    tan_face: [f64; FACES],
    /// The Coriolis parameter at the centers and the faces, in 1/s.
    f: [f64; BANDS],
    f_face: [f64; FACES],
    /// The Coriolis parameter at 45°, in 1/s.
    f45: f64,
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
            tan_face: phi_face.map(f64::tan),
            f: phi.map(|p| 2.0 * omega * p.sin()),
            f_face: phi_face.map(|p| 2.0 * omega * p.sin()),
            f45: 2.0 * omega.abs() * std::f64::consts::FRAC_1_SQRT_2,
            phi,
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

/// The speed of the internal gravity wave of the two layers of `planet` at
/// its reference temperature, in m/s.
pub fn reference_wave_speed(planet: &Planet) -> f64 {
    Params::new(planet).wave_speed()
}

/// The deformation radius of each band, in m: the speed of the internal
/// wave over `|f|`.
fn deformation_radius(p: &Params, g: &Geometry) -> [f64; BANDS] {
    let c = p.wave_speed();
    g.f.map(|f| (c / f.abs()).min(RADIUS_MAX_SHARE * p.radius))
}

/// The mixing length of band `k` over that at 45°: the deformation radius
/// grows as `1/|f|`, up to [`MIXING_MAX`].
fn mixing(g: &Geometry, k: usize) -> f64 {
    (g.f45 / g.f[k].abs()).min(MIXING_MAX)
}

/// The sink of wave activity of each band for the source `source`, with the
/// deformation radius `lr`. Each band sends its source a distance
/// `BREAK_DISTANCE` radii toward the equator, at most [`BREAK_SPAN`] of the
/// way, and toward the pole. The waves break at critical latitudes on their
/// own side of the equator, so the sink stays in the hemisphere of the
/// source, and the sum of `cos²φ` times the sink over that hemisphere equals
/// that of the source. The eddies thus conserve the angular momentum of
/// each hemisphere.
fn wave_sink(
    g: &Geometry,
    radius_m: f64,
    break_distance: f64,
    lr: &[f64; BANDS],
    source: &[f64; BANDS],
    stop: &[f64; BANDS],
) -> [f64; BANDS] {
    let cos2 = g.cos.map(|c| c * c);
    let mut sink = [0.0; BANDS];
    let mut w = [0.0; BANDS];
    for ks in 0..BANDS {
        if source[ks] == 0.0 {
            continue;
        }
        let sign = g.phi[ks].signum();
        let distance = break_distance * lr[ks];
        let mut toward_equator = distance.min(BREAK_SPAN * g.phi[ks].abs() * radius_m);
        // R15 loop: the waves break at their critical latitude `stop[ks]`
        // and do not reach the bands toward the equator from it.
        if stop[ks] > 0.0 {
            toward_equator = toward_equator.min((g.phi[ks].abs() - stop[ks]).max(0.0) * radius_m);
        }
        for (dir, share, distance) in [
            (-sign, 1.0 - BREAK_POLEWARD, toward_equator),
            (sign, BREAK_POLEWARD, distance),
        ] {
            let center = g.phi[ks] * radius_m + dir * distance;
            let width = (BREAK_WIDTH * distance).max(g.dphi * radius_m);
            let mut total = 0.0;
            for k in 0..BANDS {
                let d = (g.phi[k] * radius_m - center) / width;
                let same_side =
                    g.phi[k].signum() == sign && g.phi[k].abs() >= stop[ks] - 0.5 * g.dphi;
                w[k] = if same_side {
                    (-0.5 * d * d).exp() * cos2[k]
                } else {
                    0.0
                };
                total += w[k];
            }
            for k in 0..BANDS {
                sink[k] += share * source[ks] * cos2[ks] * w[k] / (total * cos2[k]);
            }
        }
    }
    sink
}

/// The eddy forcing of a forcing `h2e`.
#[derive(Clone, Copy)]
struct EddyForcing {
    /// The form stress, in m²/s².
    stress: [f64; BANDS],
    /// The vertical integral of the eddy flux of potential vorticity, in
    /// m²/s².
    flux: [f64; BANDS],
    /// The eddy flux of the depth of the lower layer toward the north, with
    /// the sign reversed, in m²/s: `F_s / f`, with a taper to 0 at the
    /// equator.
    thickness: [f64; BANDS],
}

/// The eddy forcing of the forcing `h2e`.
///
/// The eddies feel the slope of the interface over a deformation radius,
/// and their diffusivity grows with the deformation radius. The form stress
/// moves momentum from the upper to the lower layer (Gent and McWilliams
/// 1990). The eddies make wave activity where they grow, and the Rossby
/// waves carry it away and break, mostly toward the equator, so momentum
/// converges where the eddies grow (Held 2000; Vallis 2017).
fn eddy_forcing(p: &Params, g: &Geometry, h2e: &[f64; BANDS]) -> EddyForcing {
    eddy_forcing_stop(p, g, h2e, &[0.0; BANDS], &[1.0; BANDS])
}

/// R15 loop: [`eddy_forcing`] with the critical latitude of the waves of
/// each band.
fn eddy_forcing_stop(
    p: &Params,
    g: &Geometry,
    h2e: &[f64; BANDS],
    stop: &[f64; BANDS],
    gate: &[f64; BANDS],
) -> EddyForcing {
    let lr = deformation_radius(p, g);
    let smooth_h: [f64; BANDS] = std::array::from_fn(|k| {
        let (mut sum, mut weight) = (0.0, 0.0);
        for i in 0..BANDS {
            let d = (g.phi[i] - g.phi[k]) * p.radius / (p.closure.smooth_width * lr[k]);
            let w = (-0.5 * d * d).exp() * g.cos[i];
            sum += w * h2e[i];
            weight += w;
        }
        sum / weight
    });
    let mut thickness = [0.0; BANDS];
    for k in 1..BANDS - 1 {
        let slope = (smooth_h[k + 1] - smooth_h[k - 1]) / (2.0 * g.dy);
        let hemisphere = usize::from(g.phi[k] < 0.0);
        thickness[k] = gate[k] * p.closure.eddy_factor * p.eddy[hemisphere] * mixing(g, k) * slope;
    }
    smooth(&mut thickness, 2);
    let stress: [f64; BANDS] = std::array::from_fn(|k| g.f[k] * thickness[k]);
    // The eddy flux of the depth is `F_s / f` where the mixing length is
    // free, and it falls to 0 at the equator with `f`, as the form stress
    // does.
    let f_cap = g.f45 / MIXING_MAX;
    let thickness = std::array::from_fn(|k| thickness[k] * (g.f[k].abs() / f_cap).min(1.0));
    let source = stress.map(f64::abs);
    let sink = wave_sink(g, p.radius, p.closure.break_distance, &lr, &source, stop);
    EddyForcing {
        stress,
        flux: std::array::from_fn(|k| source[k] - sink[k]),
        thickness,
    }
}

/// The eddy force on each layer, in m/s², from the form stress `stress` and
/// the flux of potential vorticity `flux` of [`eddy_forcing`]. The vertical
/// integral of the force is `flux`, and the sum of `cos²φ flux` is 0.
fn eddy_forces(
    p: &Params,
    s: &State,
    stress: &[f64; BANDS],
    flux: &[f64; BANDS],
    out1: &mut [f64; BANDS],
    out2: &mut [f64; BANDS],
) {
    for k in 0..BANDS {
        out2[k] = stress[k] / s.h2[k] + flux[k] / p.depth;
        out1[k] = -stress[k] / (p.depth - s.h2[k]) + flux[k] / p.depth;
    }
}

/// The offset of the interface from half of the depth `depth` for the
/// linear offset `x`: linear for a small `x`, and within 0.4 of the depth,
/// so that the interface stays between the ground and the lid.
pub fn interface_offset(x: f64, depth: f64) -> f64 {
    0.4 * depth * (x / (0.4 * depth)).tanh()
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
    eddy: EddyForcing,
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
            eddy: EddyForcing {
                stress: [0.0; BANDS],
                flux: [0.0; BANDS],
                thickness: [0.0; BANDS],
            },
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

    /// The number of sub-steps of a step of `dt_s` seconds, from the
    /// fastest wind of the state, the rotation, the friction, and the
    /// relaxation of the interface.
    pub fn substeps(&self, dt_s: f64) -> usize {
        let s = &self.state;
        let wind =
            s.u1.iter()
                .chain(&s.u2)
                .fold(0.0_f64, |m, u| m.max(u.abs()));
        let f = self.geometry.f.iter().fold(0.0_f64, |m, f| m.max(f.abs()));
        let friction = self.friction_low.iter().fold(0.0_f64, |m, &r| m.max(r));
        let rate = friction.max(self.params.friction_up) + 1.0 / self.params.relax;
        let longest = self.params.longest_substep(wind, f, rate);
        ((dt_s / longest).ceil() as usize).max(1)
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
        // R15 loop: ISOTHERM_ZMOIST=1 takes the interface from the mean
        // temperature of the moist adiabat of the sea-level temperature, as
        // moist convection sets the temperature of the free troposphere in
        // the tropics (Emanuel et al. 1994) and in the middle latitudes
        // (Juckes 2000; Frierson 2008). The sensitivity `s` holds at the
        // mean temperature.
        let moist = std::env::var("ISOTHERM_ZMOIST").is_ok_and(|v| v != "0");
        let (m0, gain) = if moist {
            let m0 = moist_mean(p, mean);
            (m0, moist_mean(p, mean + 0.5) - moist_mean(p, mean - 0.5))
        } else {
            (0.0, 1.0)
        };
        for k in 0..BANDS {
            let dt = if moist {
                (moist_mean(p, forcing.temperature_k[k]) - m0) / gain
            } else {
                forcing.temperature_k[k] - mean
            };
            let x = -p.sensitivity * dt;
            self.h2e[k] = 0.5 * p.depth + interface_offset(x, p.depth);
            self.friction_low[k] =
                p.friction_low * (1.0 + (FRICTION_LAND_FACTOR - 1.0) * forcing.land[k]);
        }
        let g = &self.geometry;
        let env = |k: &str| -> f64 {
            std::env::var(k)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0)
        };
        // R15 loop: ISOTHERM_ZH2=1 drives the eddies by the slope of the
        // prognostic interface, in place of the interface that the
        // temperature asks for (Gent and McWilliams 1990; Held and Larichev
        // 1996).
        let h = if env("ISOTHERM_ZH2") > 0.0 {
            self.state.h2
        } else {
            self.h2e
        };
        // R15 loop: ISOTHERM_ZCRIT=1 stops the breaking toward the equator
        // at the critical latitude, where the upper wind falls to the phase
        // speed of the waves (Held 1975; Randel and Held 1991). The phase
        // speed is the mean wind of the two layers at the source, the speed
        // of the unstable wave of the two-layer model (Phillips 1954).
        // Mode 2 takes the phase speed 0: the waves do not enter the upper
        // easterlies (Charney and Drazin 1961; Webster and Holton 1982).
        let mut stop = [0.0; BANDS];
        let crit = env("ISOTHERM_ZCRIT");
        if crit > 0.0 {
            let s = &self.state;
            for ks in 0..BANDS {
                let c = if crit >= 2.0 {
                    0.0
                } else {
                    0.5 * (s.u1[ks] + s.u2[ks])
                };
                if c <= 0.0 && crit < 2.0 {
                    continue;
                }
                let mut k = ks;
                loop {
                    let next = if g.phi[ks] > 0.0 {
                        k.checked_sub(1)
                    } else {
                        Some(k + 1).filter(|&n| n < BANDS)
                    };
                    match next {
                        Some(n) if g.phi[n].signum() == g.phi[ks].signum() => {
                            k = n;
                            if s.u1[k] <= c {
                                stop[ks] = g.phi[k].abs();
                                break;
                            }
                        }
                        _ => break,
                    }
                }
            }
        }
        // R15 loop: ISOTHERM_ZPHIL gates the eddies by the criterion of
        // Phillips (1954): the two-layer flow is unstable only where the
        // shear u1 - u2 exceeds beta L_R^2 (Vallis 2017, section 9.6), which
        // sets the edge of the Hadley cell (Held 2000). Mode 1 is a step at
        // the criterion, and mode 2 the share 1 - beta L_R^2 / (u1 - u2) of
        // the shear above it.
        let phil = env("ISOTHERM_ZPHIL");
        let mut gate = [1.0; BANDS];
        if phil > 0.0 {
            let lr = deformation_radius(p, g);
            let s = &self.state;
            for k in 0..BANDS {
                let beta = std::f64::consts::SQRT_2 * g.f45 * g.cos[k] / p.radius;
                let critical = beta * lr[k] * lr[k];
                let shear = (s.u1[k] - s.u2[k]) * (g.f[k] * g.phi[k]).signum();
                gate[k] = if phil >= 2.0 {
                    if shear > critical {
                        1.0 - critical / shear
                    } else {
                        0.0
                    }
                } else if shear > critical {
                    1.0
                } else {
                    0.0
                };
            }
        }
        self.eddy = eddy_forcing_stop(p, g, &h, &stop, &gate);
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
        // One day at a time, so that the sub-step follows the wind.
        let whole = days.floor() as usize;
        let rest = days - whole as f64;
        for dt in
            std::iter::repeat_n(86_400.0, whole).chain((rest > 0.0).then_some(rest * 86_400.0))
        {
            let n = self.substeps(dt);
            self.run(dt / n as f64, n);
        }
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
        output.eddy_flux = self.eddy.flux;
        output.eddy_stress = self.eddy.stress;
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
        eddy_forces(p, s, &self.eddy.stress, &self.eddy.flux, &mut e1, &mut e2);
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
            out.vb[k] = r2 - r1 - p.reduced_gravity * h2y + viscosity_v() * lap;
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
            // The Eulerian mean flux of the lower layer: the residual flux
            // less the eddy flux of its depth.
            let flux = output.v2[k] * s.h2[k] + self.eddy.thickness[k];
            output.v_surface[k] = flux / (BOUNDARY_SHARE * depth);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn earth() -> Planet {
        Planet {
            radius_m: 6.371e6,
            omega: 7.292e-5,
            gravity: 9.80665,
            surface_pressure_pa: 101_325.0,
            gas_constant: 287.053,
            cp: 1004.0,
            lapse: 0.0065,
            reference_temperature_k: 288.15,
            eddy_diffusivity: [1.2e6, 0.7e6],
            closure: Closure::EARTH,
        }
    }

    /// A generator of numbers in [0, 1).
    fn random(seed: &mut u64) -> f64 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (*seed >> 11) as f64 / (1u64 << 53) as f64
    }

    #[test]
    fn the_eddy_force_conserves_momentum() {
        let planet = earth();
        let p = Params::new(&planet);
        let g = Geometry::new(planet.radius_m, planet.omega);
        let mut seed = 7_u64;
        for _ in 0..5 {
            let mut s = State::zero();
            let h2e: [f64; BANDS] =
                std::array::from_fn(|_| p.depth * (0.15 + 0.7 * random(&mut seed)));
            for k in 0..BANDS {
                s.h2[k] = p.depth * (0.1 + 0.8 * random(&mut seed));
            }
            let EddyForcing { stress, flux, .. } = eddy_forcing(&p, &g, &h2e);
            let (mut e1, mut e2) = ([0.0; BANDS], [0.0; BANDS]);
            eddy_forces(&p, &s, &stress, &flux, &mut e1, &mut e2);
            let (mut sum, mut size) = (0.0, 0.0);
            for k in 0..BANDS {
                let column = (p.depth - s.h2[k]) * e1[k] + s.h2[k] * e2[k];
                assert!(
                    (column - flux[k]).abs() < 1e-9 * (1.0 + flux[k].abs()),
                    "{k}"
                );
                sum += flux[k] * g.cos[k].powi(2);
                size += flux[k].abs() * g.cos[k].powi(2);
            }
            assert!(size > 0.0 && sum.abs() < 1e-12 * size, "{}", sum / size);
        }
    }

    #[test]
    fn the_waves_of_one_source_break_toward_the_equator() {
        let planet = earth();
        let p = Params::new(&planet);
        let g = Geometry::new(planet.radius_m, planet.omega);
        let lr = deformation_radius(&p, &g);
        for source_lat in [-50.0_f64, 45.0, 60.0] {
            let ks = (0..BANDS)
                .min_by(|&a, &b| {
                    let d = |k: usize| (g.phi[k].to_degrees() - source_lat).abs();
                    d(a).total_cmp(&d(b))
                })
                .unwrap();
            let mut source = [0.0; BANDS];
            source[ks] = 1.0;
            let sink = wave_sink(
                &g,
                p.radius,
                Closure::EARTH.break_distance,
                &lr,
                &source,
                &[0.0; BANDS],
            );
            let cos2 = |k: usize| g.cos[k].powi(2);
            let total: f64 = (0..BANDS).map(|k| sink[k] * cos2(k)).sum();
            assert!((total - cos2(ks)).abs() < 1e-12, "{total}");
            assert!(sink.iter().all(|&x| x >= 0.0));
            // The equatorward share and the distance of its center.
            let toward = |k: usize| g.phi[k].abs() < g.phi[ks].abs();
            let (mut share, mut moment) = (0.0, 0.0);
            for k in (0..BANDS).filter(|&k| toward(k)) {
                share += sink[k] * cos2(k) / cos2(ks);
                moment += sink[k] * cos2(k) * (g.phi[ks] - g.phi[k]).abs() * p.radius;
            }
            let distance = moment / (share * cos2(ks));
            let expected = Closure::EARTH.break_distance * lr[ks];
            println!("{source_lat}: share {share:.3}, distance {distance:.0} m, {expected:.0} m");
            assert!(share > 0.7, "{share}");
            assert!(
                (distance / expected - 1.0).abs() < 0.25,
                "{distance} {expected}"
            );
        }
    }

    #[test]
    fn the_deformation_radius_takes_the_speed_of_the_internal_wave() {
        let planet = earth();
        let p = Params::new(&planet);
        let g = Geometry::new(planet.radius_m, planet.omega);
        let lr = deformation_radius(&p, &g);
        let k = BANDS / 2 + 22;
        let expected = (p.reduced_gravity * p.depth / 4.0).sqrt() / g.f[k].abs();
        assert!(
            (lr[k] / expected - 1.0).abs() < 1e-12,
            "{} {expected}",
            lr[k]
        );
    }

    #[test]
    fn the_mixing_length_follows_the_rotation_of_the_planet() {
        for factor in [0.25, 1.0, 4.0] {
            let g = Geometry::new(6.371e6, 7.292e-5 * factor);
            let k45 = (0..BANDS)
                .min_by(|&a, &b| {
                    let d = |k: usize| (g.phi[k].to_degrees() - 45.0).abs();
                    d(a).total_cmp(&d(b))
                })
                .unwrap();
            assert!((mixing(&g, k45) - 1.0).abs() < 0.05, "{}", mixing(&g, k45));
            assert!((mixing(&g, BANDS / 2) - MIXING_MAX).abs() < 1e-12);
        }
    }

    #[test]
    fn the_waves_break_in_the_hemisphere_of_their_source() {
        for (factor, radius) in [(0.36, 6.371e6), (0.1, 6.371e6), (1.0, 3.39e6)] {
            let planet = Planet {
                radius_m: radius,
                omega: 7.292e-5 * factor,
                ..earth()
            };
            let p = Params::new(&planet);
            let g = Geometry::new(radius, planet.omega);
            let lr = deformation_radius(&p, &g);
            let ks = BANDS / 2 + 22;
            let mut source = [0.0; BANDS];
            source[ks] = 1.0;
            let sink = wave_sink(
                &g,
                radius,
                Closure::EARTH.break_distance,
                &lr,
                &source,
                &[0.0; BANDS],
            );
            let cos2 = |k: usize| g.cos[k].powi(2);
            let other: f64 = (0..BANDS / 2).map(|k| sink[k] * cos2(k)).sum::<f64>() / cos2(ks);
            let total: f64 = (0..BANDS).map(|k| sink[k] * cos2(k)).sum::<f64>() / cos2(ks);
            println!("{factor} × Ω, radius {radius}: other hemisphere {other:.3}");
            assert!(other < 0.05, "{other}");
            assert!((total - 1.0).abs() < 1e-12, "{total}");
        }
    }

    #[test]
    fn the_eddy_flux_of_the_depth_is_the_form_stress_over_f_and_0_at_the_equator() {
        let planet = earth();
        let p = Params::new(&planet);
        let g = Geometry::new(planet.radius_m, planet.omega);
        let h2e: [f64; BANDS] =
            std::array::from_fn(|k| p.depth * (0.5 + 0.3 * g.phi[k].sin().powi(2)));
        let e = eddy_forcing(&p, &g, &h2e);
        for k in [BANDS / 2 - 1, BANDS / 2] {
            assert!(e.thickness[k].abs() < 0.1 * e.stress[k].abs() / g.f[k].abs());
        }
        let k45 = BANDS / 2 + 22;
        let ratio = e.thickness[k45] * g.f[k45] / e.stress[k45];
        assert!((ratio - 1.0).abs() < 1e-12, "{ratio}");
    }

    #[test]
    fn the_eddy_diffusivity_follows_the_deformation_radius_and_not_the_mass_of_the_air() {
        let base = Params::new(&earth());
        for (k, d) in base.eddy.iter().zip(earth().eddy_diffusivity) {
            assert!((k / d - 1.0).abs() < 1e-3, "{k} {d}");
        }
        for pressure in [600.0, 1.0e6] {
            let p = Params::new(&Planet {
                surface_pressure_pa: pressure,
                ..earth()
            });
            assert!((p.eddy[0] / base.eddy[0] - 1.0).abs() < 1e-12);
        }
        let fast = Params::new(&Planet {
            omega: 4.0 * 7.292e-5,
            ..earth()
        });
        assert!((fast.eddy[0] / base.eddy[0] - 0.25).abs() < 1e-3);
    }
}
