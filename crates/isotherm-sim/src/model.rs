//! The energy balance model of tier 1.
//!
//! Each cell has a temperature at sea level. A sea cell has an ice
//! thickness, and a land cell has a snow mass.
//! Each step solves the energy balance of all cells together with one
//! linearized backward Euler step, so a step of any length is stable.

use isotherm_fields::{Means, Output};
use isotherm_world::{Atmosphere, Planet, World};
use vale_terrain::TexelRect;

use crate::grid::{FACES, Grid};
use crate::ocean::{Ocean, Water};
use crate::progress::{RunEnd, YearSummary, is_stable};
use crate::solver::Solver;
use crate::sun::{Sky, insolation};
use crate::{STEPS_PER_MONTH, STEPS_PER_YEAR};

/// The Stefan–Boltzmann constant, in W/(m² K⁴).
pub const SIGMA: f64 = 5.670_374e-8;

/// The version of the state of a run. A saved run of another version does
/// not open.
pub const MODEL_VERSION: u32 = 5;

/// The free constants of the model, with the values of the Earth preset.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// The reference surface pressure, in Pa.
    pub p0_pa: f64,
    /// The heat capacity of air, in J/(kg K).
    pub cp: f64,
    /// The latent heat of vaporization, in J/kg.
    pub lv: f64,
    /// The relative humidity of the air.
    pub relative_humidity: f64,
    /// The heat capacity of the mixed layer of the ocean, in J/(m² K).
    pub ocean_capacity: f64,
    /// The heat capacity of the top layer of the ground, in J/(m² K).
    pub land_capacity: f64,
    /// The freezing point of sea water, in K.
    pub freezing_k: f64,
    /// The melting point of ice and snow, in K.
    pub melting_k: f64,
    /// The conductivity of sea ice, in W/(m K).
    pub ice_conductivity: f64,
    /// The density of sea ice, in kg/m³.
    pub ice_density: f64,
    /// The latent heat of fusion, in J/kg.
    pub fusion: f64,
    /// The smallest thickness in the conduction through sea ice, in m.
    pub min_ice_m: f64,
    /// The thickness of the new ice that forms in open water, `h_0` of
    /// Hibler, as Hibler and Ackley (1982) give it, in m.
    pub new_ice_m: f64,
    /// The largest share of a sea cell under ice.
    pub max_ice_fraction: f64,
    /// The density of snow on sea ice, in kg/m³.
    pub snow_density: f64,
    /// The conductivity of snow, in W/(m K).
    pub snow_conductivity: f64,
    /// The depth of snow on sea ice that covers half of the ice, in m.
    pub snow_cover_m: f64,
    /// The albedo of the sea, of open ground, of snow, and of sea ice, in
    /// the visible band and in the infrared band.
    pub albedo_sea: [f64; 2],
    pub albedo_land: [f64; 2],
    pub albedo_snow: [f64; 2],
    pub albedo_ice: [f64; 2],
    /// The share of the light of the star that one pass through the air
    /// and the clouds reflects, and the share that it absorbs.
    pub air_reflectance: f64,
    pub air_absorption: f64,
    /// The precipitation on land, in kg/(m² s). Tier 1 has no water cycle,
    /// so this rate is the same everywhere.
    pub precipitation: f64,
    /// The temperature at which half of the precipitation falls as snow,
    /// in K.
    pub rain_snow_k: f64,
    /// The standard deviation of the temperature about the mean of a step,
    /// in K.
    pub temperature_sd_k: f64,
    /// The degree-day factor of snow, in kg/(m² K s).
    pub degree_day_snow: f64,
    /// The most snow that a cell keeps, in kg/m².
    pub max_snow_kg: f64,
    /// The lapse rate of the free air at the gravity of the Earth, in K/m.
    /// The outgoing infrared of a cell comes from the air at this rate.
    pub lapse_k_per_m: f64,
    /// `ρ c_p C_H |U|`, the sensible heat flux from the ground to the air
    /// for each K of difference, in W/(m² K).
    pub ground_exchange: f64,
    /// The wetness of the ground, the share of the evaporation of a wet
    /// surface that the ground gives.
    pub ground_wetness: f64,
    /// The weight of the air in the temperature 2 m above the ground, from
    /// the profile of the surface layer.
    pub screen_weight: f64,
    /// The optical depth of a dry atmosphere with the gases of the Earth.
    pub tau0: f64,
    /// The optical depth of each e-fold of CO2.
    pub k_co2: f64,
    /// The optical depth of each square root of a ppm of CH4.
    pub k_ch4: f64,
    /// The optical depth of each e-fold of `1 + q / q_ref`, with `q` the
    /// specific humidity.
    pub k_h2o: f64,
    /// The specific humidity of the scale of the water vapor term, in kg/kg.
    pub q_ref: f64,
    /// The reference amounts of CO2 and CH4, in ppm.
    pub co2_ref_ppm: f64,
    pub ch4_ref_ppm: f64,
    /// The exponent of the pressure in the optical depth.
    pub pressure_exponent: f64,
    /// The diffusivity of moist static energy on the Earth, in m²/s.
    pub d0: f64,
    /// The exponent of the gradient of the temperature in the diffusivity,
    /// after Lu et al. (2022).
    pub eddy_exponent: f64,
    /// The gradient of the temperature between 25° and 55° of latitude at
    /// which the diffusivity is `d0`, in K/m.
    pub reference_gradient: f64,
    /// The diffusivity of heat in the mixed layer of the ocean, in m²/s.
    pub ocean_diffusivity: f64,
    /// The largest factor of the diffusivity from a slow rotation.
    pub max_rotation_factor: f64,
    /// The rotation rate of the Earth, in rad/s.
    pub omega0: f64,
    /// The gravity of the Earth, in m/s².
    pub g0: f64,
}

impl Params {
    pub fn earth() -> Params {
        Params {
            p0_pa: 101_325.0,
            cp: 1004.0,
            lv: 2.5e6,
            relative_humidity: 0.8,
            ocean_capacity: 1025.0 * 3990.0 * 50.0,
            land_capacity: 2.1e6 * 2.0,
            freezing_k: 271.35,
            melting_k: 273.15,
            ice_conductivity: 2.0,
            ice_density: 917.0,
            fusion: 3.34e5,
            min_ice_m: 0.05,
            new_ice_m: 1.33,
            max_ice_fraction: 0.89,
            snow_density: 330.0,
            snow_conductivity: 0.31,
            snow_cover_m: 0.02,
            albedo_sea: [0.06, 0.06],
            albedo_land: [0.10, 0.30],
            albedo_snow: [0.96, 0.68],
            albedo_ice: [0.73, 0.33],
            air_reflectance: 0.253,
            air_absorption: 0.25,
            precipitation: 0.5 / 86_400.0,
            rain_snow_k: 274.15,
            temperature_sd_k: 4.5,
            degree_day_snow: 3.0 / 86_400.0,
            max_snow_kg: 1000.0,
            lapse_k_per_m: 6.5e-3,
            ground_exchange: 13.7,
            ground_wetness: 0.21,
            screen_weight: 0.43,
            tau0: 0.276,
            k_co2: 5.35 / 110.0,
            k_ch4: 1.14 / 110.0,
            k_h2o: 0.25,
            q_ref: 1e-3,
            co2_ref_ppm: 280.0,
            ch4_ref_ppm: 0.722,
            pressure_exponent: 2.0,
            d0: 0.88e6,
            ocean_diffusivity: 3.1e4,
            eddy_exponent: 2.6,
            reference_gradient: 6.3e-6,
            max_rotation_factor: 100.0,
            omega0: 7.292e-5,
            g0: 9.81,
        }
    }

    /// The albedo of a surface at the top of the atmosphere, with the share
    /// `visible` of the light in the visible band.
    pub fn albedo(&self, surface: [f64; 2], visible: f64) -> f64 {
        let r = self.air_reflectance;
        let t = 1.0 - r - self.air_absorption;
        let band = |a: f64| r + a * t * t / (1.0 - a * r);
        visible * band(surface[0]) + (1.0 - visible) * band(surface[1])
    }

    /// The share of the light of the star at the top of the atmosphere that
    /// a surface absorbs, with the share `visible` in the visible band, from
    /// the same single layer as [`Params::albedo`].
    pub fn ground_share(&self, surface: [f64; 2], visible: f64) -> f64 {
        let r = self.air_reflectance;
        let t = 1.0 - r - self.air_absorption;
        let band = |a: f64| t * (1.0 - a) / (1.0 - a * r);
        visible * band(surface[0]) + (1.0 - visible) * band(surface[1])
    }

    /// The share of the precipitation that falls as snow at the mean
    /// temperature `t`, in K.
    pub fn snow_share(&self, t: f64) -> f64 {
        0.5 * erfc((t - self.rain_snow_k) / (std::f64::consts::SQRT_2 * self.temperature_sd_k))
    }

    /// The positive degree days of each day at the mean temperature `t`,
    /// in K, after Calov and Greve (2005).
    pub fn positive_degrees(&self, t: f64) -> f64 {
        let c = t - 273.15;
        let sd = self.temperature_sd_k;
        sd / (2.0 * std::f64::consts::PI).sqrt() * (-c * c / (2.0 * sd * sd)).exp()
            + c / 2.0 * erfc(-c / (std::f64::consts::SQRT_2 * sd))
    }

    /// The share of a cell under the snow `snow_kg`, with the standard
    /// deviation `relief_m` of the heights in the cell, in the form of
    /// Essery (2006), Eq. 4.
    pub fn snow_cover(&self, snow_kg: f64, relief_m: f64) -> f64 {
        if snow_kg <= 0.0 {
            return 0.0;
        }
        0.95 * (0.1 * snow_kg).tanh() * (snow_kg / (snow_kg + 0.15 * relief_m)).sqrt()
    }

    /// The optical depth of the gases other than water vapor.
    pub fn dry_optical_depth(&self, atmosphere: &Atmosphere) -> f64 {
        let co2 = self.k_co2 * (atmosphere.co2_ppm.max(1e-3) / self.co2_ref_ppm).ln();
        let ch4 = self.k_ch4 * (atmosphere.ch4_ppm.max(0.0).sqrt() - self.ch4_ref_ppm.sqrt());
        (self.tau0 + co2 + ch4).max(0.0)
    }

    /// The infrared optical depth of the atmosphere with the specific
    /// humidity `q`.
    pub fn optical_depth(&self, atmosphere: &Atmosphere, q: f64) -> f64 {
        let pressure = (atmosphere.surface_pressure_pa / self.p0_pa).powf(self.pressure_exponent);
        pressure * (self.dry_optical_depth(atmosphere) + self.k_h2o * (1.0 + q / self.q_ref).ln())
    }
}

/// The complementary error function, after Abramowitz and Stegun (1964),
/// 7.1.26. The error is below 1.5 × 10⁻⁷.
fn erfc(x: f64) -> f64 {
    let z = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736
                + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    let e = poly * (-z * z).exp();
    if x >= 0.0 { e } else { 2.0 - e }
}

/// The saturation specific humidity and its derivative at `t`, in K, after
/// Bolton (1980).
fn saturation(t: f64, pressure_pa: f64) -> (f64, f64) {
    let t = t.max(100.0);
    let es = 611.2 * (17.67 * (t - 273.15) / (t - 29.65)).exp();
    let q = (0.622 * es / pressure_pa).min(1.0);
    (q, q * 17.67 * 243.5 / ((t - 29.65) * (t - 29.65)))
}

/// The state of a run that a save keeps.
#[derive(Clone, Debug, PartialEq)]
pub struct RunState {
    pub face_size: usize,
    pub step: u64,
    /// The temperature at sea level of each cell, in K.
    pub temperature_k: Vec<f64>,
    /// The temperature of the ground of each land cell and of the surface
    /// of the floes of each sea cell, in K.
    pub ground_k: Vec<f64>,
    /// The thickness of the sea ice of each cell, in m.
    pub ice_m: Vec<f64>,
    /// The share of each sea cell under ice.
    pub ice_fraction: Vec<f64>,
    /// The snow of each band of height of each land cell, and the snow on
    /// the floes of each sea cell in its first band, in kg/m².
    pub snow_kg: Vec<f64>,
    pub means: Means,
    /// The key of the settings that the run started with. The model keeps
    /// it and does not read it.
    pub settings_key: u64,
    pub end: Option<RunEnd>,
    /// The global means of each finished year.
    pub years: Vec<YearSummary>,
    /// The sums over the steps of the current year of the global means of
    /// the absorbed light and of the outgoing infrared, in W/m².
    pub year_energy: [f64; 2],
}

impl RunState {
    pub fn heap_bytes(&self) -> u64 {
        ((self.temperature_k.capacity()
            + self.ground_k.capacity()
            + self.ice_m.capacity()
            + self.ice_fraction.capacity()
            + self.snow_kg.capacity())
            * 8) as u64
            + self.means.heap_bytes()
            + (self.years.capacity() * size_of::<YearSummary>()) as u64
    }
}

/// The bands of height of the land of each cell, each with its own snow.
pub const SNOW_BANDS: usize = 4;

/// The f64 buffers of a model for each cell, other than the solver.
pub const F64_PER_CELL: usize = 19 + 3 * SNOW_BANDS;

/// A run of the model on one world.
pub struct Model {
    params: Params,
    sky: Sky,
    grid: Grid,
    solver: Solver,
    ocean: Ocean,
    water: Vec<Water>,
    /// The conductance of the diffusion of the ocean on the unit sphere,
    /// in W/K.
    ocean_conductance: f64,
    atmosphere: Atmosphere,
    dt: f64,
    /// `p_s D / (g R²)`, the factor of the Laplacian of moist static energy.
    diffusion: f64,
    /// The diffusivity at the reference gradient, in m²/s.
    base_diffusivity: f64,
    /// The diffusivity of each hemisphere in the last step, north first,
    /// in m²/s.
    eddy: [f64; 2],
    radius_m: f64,
    /// The largest diffusivity, in m²/s.
    max_diffusivity: f64,
    air_capacity: f64,
    lapse: f64,
    /// The pressure factor of the optical depth and the dry optical depth.
    pressure_factor: f64,
    dry_tau: f64,
    /// The albedo of each surface at the top of the atmosphere, for the
    /// light of the star.
    albedo_sea: f64,
    albedo_land: f64,
    albedo_snow: f64,
    albedo_ice: f64,
    /// The share of the light of the star at the top of the atmosphere that
    /// open ground and snow absorb.
    ground_share_land: f64,
    ground_share_snow: f64,
    ground_share_sea: f64,
    ground_share_ice: f64,
    land: Vec<bool>,
    height_m: Vec<f64>,
    /// The mean height of each band of the land of each cell, the quarters
    /// of its land from the lowest to the highest, and the standard
    /// deviation of the heights in each band, in m.
    band_height_m: Vec<[f64; SNOW_BANDS]>,
    band_relief_m: Vec<[f64; SNOW_BANDS]>,
    temperature: Vec<f64>,
    /// The temperature of the ground of each land cell, in K.
    ground: Vec<f64>,
    /// The terms of the energy balance of the ground of each land cell in
    /// a step: `a_g δT_g = r_g − f_a δT`.
    ground_a: Vec<f64>,
    ground_r: Vec<f64>,
    ground_f: Vec<f64>,
    ice: Vec<f64>,
    /// The share of each sea cell under ice.
    ice_fraction: Vec<f64>,
    /// The heat that the open water between the floes gives to the air in
    /// a step, `q + q' δT`, in W/m².
    lead_q: Vec<f64>,
    lead_dq: Vec<f64>,
    snow: Vec<f64>,
    sun: Vec<f64>,
    h: Vec<f64>,
    dh: Vec<f64>,
    diag: Vec<f64>,
    rhs: Vec<f64>,
    delta: Vec<f64>,
    lap: Vec<f64>,
    out_t: Vec<f64>,
    out_ice: Vec<f64>,
    means: Means,
    step: u64,
    iterations: usize,
    settings_key: u64,
    end: Option<RunEnd>,
    years: Vec<YearSummary>,
    year_energy: [f64; 2],
}

impl Model {
    /// A run that starts at the local radiative balance of each cell.
    pub fn new(world: &World, face_size: usize) -> Model {
        Model::with_params(world, face_size, Params::earth())
    }

    pub fn with_params(world: &World, face_size: usize, params: Params) -> Model {
        let mut model = Model::build(world, face_size, params);
        model.start();
        model
    }

    fn build(world: &World, face_size: usize, params: Params) -> Model {
        let planet: &Planet = &world.planet;
        let grid = Grid::new(face_size);
        let n = grid.len();
        let sky = Sky::new(planet);
        let atmosphere = planet.atmosphere;
        let ps = atmosphere.surface_pressure_pa;
        let g = planet.gravity;
        let omega = std::f64::consts::TAU / planet.rotation.sidereal_day_s.abs();
        let rotation = ((params.omega0 / omega).powi(2)).min(params.max_rotation_factor);
        let d = params.d0 * (ps / params.p0_pa) * rotation;
        let r = planet.radius_m;
        let terrain = sample_terrain(world, &grid);
        let zeros = || vec![0.0; n];
        let visible = planet.star.visible_fraction();
        Model {
            albedo_sea: params.albedo(params.albedo_sea, visible),
            albedo_land: params.albedo(params.albedo_land, visible),
            albedo_snow: params.albedo(params.albedo_snow, visible),
            albedo_ice: params.albedo(params.albedo_ice, visible),
            ground_share_land: params.ground_share(params.albedo_land, visible),
            ground_share_snow: params.ground_share(params.albedo_snow, visible),
            ground_share_sea: params.ground_share(params.albedo_sea, visible),
            ground_share_ice: params.ground_share(params.albedo_ice, visible),
            sky,
            solver: Solver::new(&grid),
            ocean: Ocean::new(&grid),
            water: vec![Water::Land; n],
            ocean_conductance: params.ocean_capacity * params.ocean_diffusivity / (r * r),
            atmosphere,
            dt: sky.period_s() / f64::from(STEPS_PER_YEAR),
            diffusion: ps * d / (g * r * r),
            base_diffusivity: d,
            eddy: [d; 2],
            radius_m: r,
            max_diffusivity: params.d0 * params.max_rotation_factor,
            air_capacity: ps * params.cp / g,
            lapse: params.lapse_k_per_m * g / params.g0,
            pressure_factor: (ps / params.p0_pa).powf(params.pressure_exponent),
            dry_tau: params.dry_optical_depth(&atmosphere),
            land: terrain.land,
            height_m: terrain.height_m,
            band_height_m: terrain.band_height_m,
            band_relief_m: terrain.band_relief_m,
            temperature: zeros(),
            ground: zeros(),
            ground_a: zeros(),
            ground_r: zeros(),
            ground_f: zeros(),
            ice: zeros(),
            ice_fraction: zeros(),
            lead_q: zeros(),
            lead_dq: zeros(),
            snow: vec![0.0; n * SNOW_BANDS],
            sun: zeros(),
            h: zeros(),
            dh: zeros(),
            diag: zeros(),
            rhs: zeros(),
            delta: zeros(),
            lap: zeros(),
            out_t: zeros(),
            out_ice: zeros(),
            means: Means::new(face_size, &Output::ALL),
            step: 0,
            iterations: 0,
            settings_key: 0,
            end: None,
            years: Vec::new(),
            year_energy: [0.0; 2],
            params,
            grid,
        }
    }

    /// Sets each cell to the balance of the yearly mean insolation and the
    /// outgoing infrared, with no snow and no ice, and with open water no
    /// colder than its freezing point.
    fn start(&mut self) {
        let samples = 72;
        let stride = STEPS_PER_YEAR / samples;
        self.rhs.fill(0.0);
        for k in 0..samples {
            let t0 = f64::from(k * stride) * self.dt;
            insolation(&self.sky, &self.grid, t0, self.dt, &mut self.sun);
            for (sum, s) in self.rhs.iter_mut().zip(&self.sun) {
                *sum += s / f64::from(samples);
            }
        }
        for i in 0..self.grid.len() {
            let z = self.height_m[i];
            let (mut lo, mut hi) = (100.0, 400.0);
            for _ in 0..50 {
                let ts = (lo + hi) / 2.0;
                let albedo = if self.land[i] {
                    self.albedo_land
                } else {
                    self.albedo_sea
                };
                let net = self.rhs[i] * (1.0 - albedo) - self.olr(ts).0;
                if net > 0.0 { lo = ts } else { hi = ts }
            }
            let mut t = lo + self.lapse * z;
            if !self.land[i] {
                t = t.max(self.params.freezing_k);
            }
            self.temperature[i] = t;
            self.ground[i] = t - self.lapse * z;
        }
        self.ice.fill(0.0);
        self.ice_fraction.fill(0.0);
        self.snow.fill(0.0);
    }

    /// The share of a cell under snow or sea ice.
    fn cover(&self, i: usize) -> f64 {
        if self.land[i] {
            let snow = &self.snow[i * SNOW_BANDS..(i + 1) * SNOW_BANDS];
            snow.iter()
                .zip(self.band_relief_m[i])
                .map(|(&s, relief)| self.params.snow_cover(s, relief))
                .sum::<f64>()
                / SNOW_BANDS as f64
        } else {
            self.ice_fraction[i]
        }
    }

    /// The albedo of a cell at the top of the atmosphere.
    fn albedo(&self, i: usize) -> f64 {
        let f = self.cover(i);
        if self.land[i] {
            self.albedo_land + (self.albedo_snow - self.albedo_land) * f
        } else {
            let ice = self.albedo_ice + (self.albedo_snow - self.albedo_ice) * self.snow_on_ice(i);
            self.albedo_sea + (ice - self.albedo_sea) * f
        }
    }

    /// The share of the floes of a sea cell under snow.
    fn snow_on_ice(&self, i: usize) -> f64 {
        let depth = self.snow[i * SNOW_BANDS] / self.params.snow_density;
        depth / (depth + self.params.snow_cover_m)
    }

    /// The share of the light at the top of the atmosphere that the floes of
    /// a sea cell absorb.
    fn floe_share(&self, i: usize) -> f64 {
        self.ground_share_ice
            + (self.ground_share_snow - self.ground_share_ice) * self.snow_on_ice(i)
    }

    /// The conductance of the floes and their snow, in W/(m² K).
    fn floe_conductance(&self, i: usize) -> f64 {
        let p = &self.params;
        let a = self.ice_fraction[i];
        let ice = (self.ice[i] / a).max(p.min_ice_m);
        let snow = self.snow[i * SNOW_BANDS] / p.snow_density;
        1.0 / (ice / p.ice_conductivity + snow / p.snow_conductivity)
    }

    /// The outgoing infrared at the surface temperature `ts` and its
    /// derivative, with the humidity of the air at `ts`.
    fn olr(&self, ts: f64) -> (f64, f64) {
        let p = &self.params;
        let ps = self.atmosphere.surface_pressure_pa;
        let (qs, dqs) = saturation(ts, ps);
        let q = p.relative_humidity * qs;
        let k = self.pressure_factor * p.k_h2o;
        let tau = self.pressure_factor * self.dry_tau + k * (1.0 + q / p.q_ref).ln();
        let dtau = k * p.relative_humidity * dqs / (p.q_ref + q);
        let d = 1.0 + 0.75 * tau;
        let emission = SIGMA * ts.powi(4);
        let olr = emission / d;
        let derivative = 4.0 * SIGMA * ts.powi(3) / d - emission * 0.75 * dtau / (d * d);
        (olr, derivative)
    }

    /// The flux of heat from the ground at `tg` to the air at `ta`, both in
    /// K, and its derivatives by `tg` and by `ta`: the sensible heat, the
    /// latent heat, and the net infrared between the ground and the air.
    fn ground_flux(&self, tg: f64, ta: f64, wetness: f64) -> (f64, f64, f64) {
        let p = &self.params;
        let ps = self.atmosphere.surface_pressure_pa;
        let (qa, dqa) = saturation(ta, ps);
        let (qg, dqg) = saturation(tg, ps);
        let q = p.relative_humidity * qa;
        let tau = self.pressure_factor * (self.dry_tau + p.k_h2o * (1.0 + q / p.q_ref).ln());
        let emissivity = 1.0 - (-1.66 * tau).exp();
        let k = p.ground_exchange;
        let wet = k / p.cp * p.lv * wetness;
        let flux = k * (tg - ta) + wet * (qg - q) + emissivity * SIGMA * (tg.powi(4) - ta.powi(4));
        let fg = k + wet * dqg + 4.0 * emissivity * SIGMA * tg.powi(3);
        let fa = -k - wet * p.relative_humidity * dqa - 4.0 * emissivity * SIGMA * ta.powi(3);
        (flux, fg, fa)
    }

    /// The infrared of the surface at `tg` that goes through the air at
    /// `ta` to space, beyond the infrared of a surface at `ta`, and its
    /// derivatives by `tg` and by `ta`.
    fn window(&self, tg: f64, ta: f64) -> (f64, f64, f64) {
        let p = &self.params;
        let (qa, _) = saturation(ta, self.atmosphere.surface_pressure_pa);
        let q = p.relative_humidity * qa;
        let tau = self.pressure_factor * (self.dry_tau + p.k_h2o * (1.0 + q / p.q_ref).ln());
        let through = (-1.66 * tau).exp();
        (
            through * SIGMA * (tg.powi(4) - ta.powi(4)),
            4.0 * through * SIGMA * tg.powi(3),
            -4.0 * through * SIGMA * ta.powi(3),
        )
    }

    /// The temperature 2 m above the ground, between the ground at `tg`
    /// and the air at `ta`.
    fn screen(&self, ta: f64, tg: f64) -> f64 {
        tg + self.params.screen_weight * (ta - tg)
    }

    /// The surface air temperature of a cell, in K.
    fn surface_air_k(&self, i: usize) -> f64 {
        let ta = self.temperature[i] - self.lapse * self.height_m[i];
        if self.land[i] {
            self.screen(ta, self.ground[i])
        } else if self.ice[i] > 0.0 {
            let a = self.ice_fraction[i];
            a * self.screen(ta, self.ground[i])
                + (1.0 - a) * self.screen(ta, self.params.freezing_k)
        } else {
            ta
        }
    }

    /// Sets the diffusivity of each hemisphere from the gradient of the
    /// temperature between 25° and 55° of latitude, after the form of Lu et
    /// al. (2022), Eq. 2, with a tuned exponent.
    fn update_eddy_diffusivity(&mut self) {
        let p = &self.params;
        let mut sums = [[0.0; 2]; 4];
        for i in 0..self.grid.len() {
            let lat = self.grid.lat_lon(i).0.to_degrees();
            let w = self.grid.area(i);
            let band = match lat.abs() {
                x if (25.0..35.0).contains(&x) => 0,
                x if (45.0..55.0).contains(&x) => 1,
                _ => continue,
            };
            let k = 2 * usize::from(lat < 0.0) + band;
            sums[k][0] += self.temperature[i] * w;
            sums[k][1] += w;
        }
        let distance = 20f64.to_radians() * self.radius_m;
        let mut factor = [1.0; 2];
        for h in 0..2 {
            let warm = sums[2 * h][0] / sums[2 * h][1];
            let cold = sums[2 * h + 1][0] / sums[2 * h + 1][1];
            let gradient = (warm - cold).abs() / distance;
            let d = self.base_diffusivity * (gradient / p.reference_gradient).powf(p.eddy_exponent);
            self.eddy[h] = d.min(self.max_diffusivity);
            factor[h] = self.eddy[h] / self.base_diffusivity;
        }
        self.solver
            .stencil_mut()
            .set_hemispheres(factor[0], factor[1]);
    }

    /// Diffuses the heat of the mixed layer between the sea cells. The heat
    /// that reaches a cell under ice melts the ice from below.
    fn transport_ocean_heat(&mut self) {
        let p = &self.params;
        let n = self.grid.len();
        let capacity = self.air_capacity + p.ocean_capacity;
        for i in 0..n {
            self.water[i] = if self.land[i] {
                Water::Land
            } else if self.ice[i] > 0.0 {
                Water::Frozen
            } else {
                Water::Open
            };
            self.lap[i] = capacity;
        }
        self.ocean.diffuse(
            &self.grid,
            &self.water,
            self.ocean_conductance,
            &self.lap,
            self.dt,
            p.freezing_k,
            &mut self.temperature,
            &mut self.rhs,
        );
        let latent = p.ice_density * p.fusion;
        for i in 0..n {
            if self.water[i] != Water::Frozen {
                continue;
            }
            let melt = self.dt * self.rhs[i] / latent;
            let ice = self.ice[i];
            if melt >= ice {
                self.ice[i] = 0.0;
                self.ice_fraction[i] = 0.0;
                self.temperature[i] = p.freezing_k + (melt - ice) * latent / capacity;
            } else {
                let a = self.ice_fraction[i];
                self.ice_fraction[i] = (a - a / (2.0 * ice) * melt).max(1e-3);
                self.ice[i] = ice - melt;
            }
        }
    }

    /// Advances the run by one step.
    pub fn step(&mut self) {
        let n = self.grid.len();
        let t0 = self.step as f64 * self.dt;
        insolation(&self.sky, &self.grid, t0, self.dt, &mut self.sun);
        let p = self.params.clone();
        let ps = self.atmosphere.surface_pressure_pa;
        let (mut absorbed, mut outgoing) = (0.0, 0.0);
        for i in 0..n {
            let t = self.temperature[i];
            // The outgoing infrared comes from the free air above the cell.
            let ts = t - self.lapse * self.height_m[i];
            let ice = self.ice[i];
            let albedo = self.albedo(i);
            let (olr, dolr) = self.olr(ts);
            let area = self.grid.area(i);
            absorbed += self.sun[i] * (1.0 - albedo) * area;
            outgoing += olr * area;
            let (qs, dqs) = saturation(t, ps);
            self.h[i] = p.cp * t + p.lv * p.relative_humidity * qs;
            self.dh[i] = p.cp + p.lv * p.relative_humidity * dqs;
            // The ground and the floes have their own balance, so only open
            // water adds to the heat capacity of the air.
            let surface = if self.land[i] || ice > 0.0 {
                0.0
            } else {
                p.ocean_capacity
            };
            let mut net = self.sun[i] * (1.0 - albedo) - olr;
            let mut diag = (self.air_capacity + surface) / self.dt + dolr;
            if self.land[i] {
                // The ground takes its share of the light and gives heat to
                // the air. Its balance is solved for each cell and folded
                // into the balance of the air.
                let f = self.cover(i);
                let share =
                    self.ground_share_land + (self.ground_share_snow - self.ground_share_land) * f;
                let to_ground = self.sun[i] * share;
                let tg = self.ground[i];
                let (flux, fg, fa) = self.ground_flux(tg, ts, p.ground_wetness);
                let (w, wg, wa) = self.window(tg, ts);
                let a = p.land_capacity / self.dt + fg + wg;
                let rg = to_ground - flux - w;
                net += flux - to_ground + fg * rg / a;
                diag += -fa + fg * (fa + wa) / a;
                outgoing += w * area;
                self.ground_a[i] = a;
                self.ground_r[i] = rg;
                self.ground_f[i] = fa + wa;
            }
            if !self.land[i] && ice > 0.0 {
                // The surface of the floes has no heat capacity. It takes
                // its share of the light and the heat that the ice conducts
                // from the water at the freezing point, and it gives heat to
                // the air. Its balance is folded into the balance of the air.
                let a = self.ice_fraction[i];
                let k = self.floe_conductance(i);
                let light = self.sun[i] * self.floe_share(i);
                let tsurf = self.ground[i].min(p.melting_k);
                let (flux, fg, fa) = self.ground_flux(tsurf, ts, 1.0);
                let (w, wg, wa) = self.window(tsurf, ts);
                let ai = k + fg + wg;
                let ri = light + k * (p.freezing_k - tsurf) - flux - w;
                if tsurf + ri / ai >= p.melting_k {
                    // A melting surface stays at the melting point.
                    let (flux, _, fa) = self.ground_flux(p.melting_k, ts, 1.0);
                    let (w, _, wa) = self.window(p.melting_k, ts);
                    net += a * flux;
                    diag -= a * fa;
                    outgoing += a * w * area;
                    self.ground_a[i] = f64::INFINITY;
                    self.ground_r[i] = flux + w;
                    self.ground_f[i] = fa + wa;
                } else {
                    net += a * (flux + fg * ri / ai);
                    diag += a * (-fa + fg * (fa + wa) / ai);
                    outgoing += a * w * area;
                    self.ground_a[i] = ai;
                    self.ground_r[i] = ri;
                    self.ground_f[i] = fa + wa;
                }
                net -= a * light;
                // The open water between the floes stays at the freezing
                // point. It takes its share of the light and gives heat to
                // the air.
                let water = self.sun[i] * self.ground_share_sea;
                let (flux, _, fa) = self.ground_flux(p.freezing_k, ts, 1.0);
                let (w, _, wa) = self.window(p.freezing_k, ts);
                net += (1.0 - a) * (flux - water);
                diag -= (1.0 - a) * fa;
                outgoing += (1.0 - a) * w * area;
                self.lead_q[i] = (1.0 - a) * (flux + w - water);
                self.lead_dq[i] = (1.0 - a) * (fa + wa);
            }
            self.diag[i] = diag;
            self.rhs[i] = net;
        }
        self.update_eddy_diffusivity();
        self.solver.stencil().apply(&self.h, &mut self.lap);
        for (r, l) in self.rhs.iter_mut().zip(&self.lap) {
            *r += self.diffusion * l;
        }
        self.iterations = self.solver.solve(
            &self.grid,
            &self.diag,
            self.diffusion,
            &self.dh,
            &self.rhs,
            &mut self.delta,
        );
        let latent = p.ice_density * p.fusion;
        for i in 0..n {
            let mut t = self.temperature[i] + self.delta[i];
            if !self.land[i] {
                let mut ice = self.ice[i];
                let mut a = self.ice_fraction[i];
                if ice > 0.0 {
                    let k = self.floe_conductance(i);
                    let light = self.sun[i] * self.floe_share(i);
                    let mut grow;
                    let mut tsurf = p.melting_k;
                    if self.ground_a[i].is_infinite() {
                        // The surface melts with the heat that it does not
                        // give to the air or conduct, first the snow and
                        // then the ice.
                        let flux = self.ground_r[i] + self.ground_f[i] * self.delta[i];
                        let surplus = (light + k * (p.freezing_k - p.melting_k) - flux).max(0.0);
                        let mut melt = self.dt * surplus / p.fusion;
                        let snow = melt.min(self.snow[i * SNOW_BANDS]);
                        self.snow[i * SNOW_BANDS] -= snow;
                        melt -= snow;
                        grow = self.dt * a * k * (p.freezing_k - p.melting_k) / latent
                            - a * melt * p.fusion / latent;
                        self.ground[i] = p.melting_k;
                    } else {
                        tsurf = self.ground[i].min(p.melting_k)
                            + (self.ground_r[i] - self.ground_f[i] * self.delta[i])
                                / self.ground_a[i];
                        tsurf = tsurf.min(p.melting_k);
                        // Growth at the base of the floes, from the
                        // conduction through them.
                        grow = self.dt * a * k * (p.freezing_k - tsurf) / latent;
                        self.ground[i] = tsurf;
                    }
                    // Snow falls on the floes.
                    let air = self.screen(t, tsurf);
                    let snow = &mut self.snow[i * SNOW_BANDS];
                    *snow =
                        (*snow + self.dt * p.precipitation * p.snow_share(air)).min(p.max_snow_kg);
                    // The open water freezes, or its heat melts the floes.
                    let lead =
                        self.dt * (self.lead_q[i] + self.lead_dq[i] * self.delta[i]) / latent;
                    grow += lead;
                    // New ice in the open water closes it, and melt opens
                    // it, after Hibler and Ackley (1982).
                    if lead > 0.0 {
                        a += lead / p.new_ice_m;
                    }
                    if grow < 0.0 {
                        a += a / (2.0 * ice) * grow;
                    }
                    ice += grow;
                    if ice <= 0.0 {
                        let left = -ice * latent;
                        ice = 0.0;
                        a = 0.0;
                        self.snow[i * SNOW_BANDS] = 0.0;
                        t = p.freezing_k + left / (self.air_capacity + p.ocean_capacity);
                    } else {
                        a = a.clamp((ice / p.new_ice_m).min(1e-3), p.max_ice_fraction);
                        a = a.max(1e-3);
                    }
                } else if t < p.freezing_k {
                    let capacity = self.air_capacity + p.ocean_capacity;
                    ice = capacity * (p.freezing_k - t) / latent;
                    a = (ice / p.new_ice_m).min(p.max_ice_fraction);
                    t = p.freezing_k;
                    self.ground[i] = t;
                }
                self.ice[i] = ice;
                self.ice_fraction[i] = a;
            } else {
                let mut tg = self.ground[i]
                    + (self.ground_r[i] - self.ground_f[i] * self.delta[i]) / self.ground_a[i];
                // The temperature of a step has a normal spread about its
                // mean, so snow can fall and melt in the same step.
                // Each band of height has the temperature of the cell less
                // the lapse rate of the free air times its height above the
                // mean height of the cell.
                let ts = self.screen(t - self.lapse * self.height_m[i], tg);
                let mut melted = 0.0;
                for k in 0..SNOW_BANDS {
                    let band = ts - self.lapse * (self.band_height_m[i][k] - self.height_m[i]);
                    let snow = &mut self.snow[i * SNOW_BANDS + k];
                    let fresh = *snow + self.dt * p.precipitation * p.snow_share(band);
                    let melt = (self.dt * p.degree_day_snow * p.positive_degrees(band)).min(fresh);
                    *snow = (fresh - melt).min(p.max_snow_kg);
                    melted += melt / SNOW_BANDS as f64;
                }
                tg -= melted * p.fusion / p.land_capacity;
                self.ground[i] = tg;
            }
            self.temperature[i] = t;
        }
        if self.ocean_conductance > 0.0 {
            self.transport_ocean_heat();
        }
        for i in 0..n {
            let ts = self.surface_air_k(i);
            self.out_t[i] = ts - 273.15;
            self.out_ice[i] = self.cover(i);
        }
        let month = (self.step % u64::from(STEPS_PER_YEAR)) as usize / STEPS_PER_MONTH as usize;
        self.means.add(month, &[&self.out_t, &self.out_ice]);
        let sphere = 4.0 * std::f64::consts::PI;
        self.year_energy[0] += absorbed / sphere;
        self.year_energy[1] += outgoing / sphere;
        self.step += 1;
        // The last step of a month closes it, so a run of whole years has
        // the mean of each month.
        if self.step.is_multiple_of(u64::from(STEPS_PER_MONTH)) {
            self.means.close();
            if !self.is_healthy() {
                self.end = Some(RunEnd::Failed);
                return;
            }
        }
        if self.step.is_multiple_of(u64::from(STEPS_PER_YEAR)) {
            self.finish_year();
        }
    }

    /// True when each value of the state is finite, and each temperature
    /// is above 0 K.
    fn is_healthy(&self) -> bool {
        self.temperature.iter().all(|t| t.is_finite() && *t > 0.0)
            && self.ground.iter().all(|t| t.is_finite())
            && self.ice.iter().all(|x| x.is_finite())
            && self.snow.iter().all(|x| x.is_finite())
    }

    /// Adds the global means of the year that ends to the log, and stops a
    /// stable run.
    fn finish_year(&mut self) {
        let field = self.means.field(Output::Temperature);
        let sum: f64 = field
            .year
            .iter()
            .enumerate()
            .map(|(i, &t)| f64::from(t) * self.grid.area(i))
            .sum();
        let steps = f64::from(STEPS_PER_YEAR);
        self.years.push(YearSummary {
            mean_c: sum / (4.0 * std::f64::consts::PI),
            absorbed_w: self.year_energy[0] / steps,
            outgoing_w: self.year_energy[1] / steps,
        });
        self.year_energy = [0.0; 2];
        let means: Vec<f64> = self.years.iter().map(|y| y.mean_c).collect();
        if is_stable(&means) {
            self.end = Some(RunEnd::Stable);
        }
    }

    /// Advances the run by up to `steps` steps, and stops early when the
    /// run ends. Returns the steps that it took.
    pub fn run(&mut self, steps: u64) -> u64 {
        for k in 0..steps {
            if self.end.is_some() {
                return k;
            }
            self.step();
        }
        steps
    }

    /// Why the run stopped, or `None` while it goes on.
    pub fn end(&self) -> Option<RunEnd> {
        self.end
    }

    /// The global means of each finished year.
    pub fn years(&self) -> &[YearSummary] {
        &self.years
    }

    #[cfg(test)]
    pub(crate) fn years_capacity(&self) -> usize {
        self.years.capacity()
    }

    /// The key of the settings that the run started with.
    pub fn settings_key(&self) -> u64 {
        self.settings_key
    }

    pub fn set_settings_key(&mut self, key: u64) {
        self.settings_key = key;
    }

    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    pub fn params(&self) -> &Params {
        &self.params
    }

    /// The length of a step, in seconds.
    pub fn dt_s(&self) -> f64 {
        self.dt
    }

    pub fn step_count(&self) -> u64 {
        self.step
    }

    /// The year of the next step, from 0.
    pub fn year(&self) -> u64 {
        self.step / u64::from(STEPS_PER_YEAR)
    }

    /// The month of the next step, from 0 to 11.
    pub fn month(&self) -> usize {
        (self.step % u64::from(STEPS_PER_YEAR)) as usize / STEPS_PER_MONTH as usize
    }

    /// The iterations of the last linear solve.
    pub fn iterations(&self) -> usize {
        self.iterations
    }

    pub fn means(&self) -> &Means {
        &self.means
    }

    /// The temperature at sea level of each cell, in K.
    pub fn sea_level_temperature_k(&self) -> &[f64] {
        &self.temperature
    }

    /// The temperature of the ground of each land cell and of the surface
    /// of the floes of each sea cell, in K.
    pub fn ground_temperature_k(&self) -> &[f64] {
        &self.ground
    }

    /// The share of each sea cell under ice.
    pub fn ice_fraction(&self) -> &[f64] {
        &self.ice_fraction
    }

    /// The diffusivity of moist static energy of each hemisphere in the
    /// last step, north first, in m²/s.
    pub fn diffusivity(&self) -> [f64; 2] {
        self.eddy
    }

    /// The thickness of the sea ice of each cell, in m.
    pub fn ice_m(&self) -> &[f64] {
        &self.ice
    }

    /// The snow of each band of height of each land cell, and the snow on
    /// the floes of each sea cell in its first band, in kg/m².
    pub fn snow_kg(&self) -> &[f64] {
        &self.snow
    }

    /// The share of each cell under snow or sea ice.
    pub fn ice_cover(&self, out: &mut [f64]) {
        for (i, out) in out.iter_mut().enumerate() {
            *out = self.cover(i);
        }
    }

    /// The mean height of the land of each cell, in m. A sea cell has 0.
    pub fn height_m(&self) -> &[f64] {
        &self.height_m
    }

    pub fn land(&self) -> &[bool] {
        &self.land
    }

    /// The temperature at the height of each cell, in °C.
    pub fn surface_temperature_c(&self, out: &mut [f64]) {
        for (i, out) in out.iter_mut().enumerate() {
            *out = self.surface_air_k(i) - 273.15;
        }
    }

    /// The mean of the outgoing infrared over the planet, in W/m².
    pub fn mean_olr(&self) -> f64 {
        let sum: f64 = (0..self.grid.len())
            .map(|i| {
                let ts = self.temperature[i] - self.lapse * self.height_m[i];
                self.olr(ts).0 * self.grid.area(i)
            })
            .sum();
        sum / (4.0 * std::f64::consts::PI)
    }

    /// The mean of a field over the planet, weighted by area.
    pub fn global_mean(&self, values: &[f64]) -> f64 {
        let sum: f64 = (0..self.grid.len())
            .map(|i| values[i] * self.grid.area(i))
            .sum();
        sum / (4.0 * std::f64::consts::PI)
    }

    pub fn snapshot(&self) -> RunState {
        RunState {
            face_size: self.grid.n(),
            step: self.step,
            temperature_k: self.temperature.clone(),
            ground_k: self.ground.clone(),
            ice_m: self.ice.clone(),
            ice_fraction: self.ice_fraction.clone(),
            snow_kg: self.snow.clone(),
            means: self.means.clone(),
            settings_key: self.settings_key,
            end: self.end,
            years: self.years.clone(),
            year_energy: self.year_energy,
        }
    }

    /// A run that continues a saved state on `world`.
    pub fn restore(world: &World, state: RunState) -> Result<Model, String> {
        let n = state.face_size;
        if n < 2 {
            return Err(format!("A grid of {n} cells is too small."));
        }
        let mut model = Model::build(world, n, Params::earth());
        let cells = model.grid.len();
        let fits = state.temperature_k.len() == cells
            && state.ground_k.len() == cells
            && state.ice_m.len() == cells
            && state.ice_fraction.len() == cells
            && state.snow_kg.len() == cells * SNOW_BANDS
            && state.means.outputs() == Output::ALL
            && state.means.fields().iter().all(|f| f.face_size == n);
        if !fits {
            return Err("The saved run does not match its grid.".to_owned());
        }
        model.step = state.step;
        model.temperature = state.temperature_k;
        model.ground = state.ground_k;
        model.ice = state.ice_m;
        model.ice_fraction = state.ice_fraction;
        model.snow = state.snow_kg;
        model.means = state.means;
        model.settings_key = state.settings_key;
        model.end = state.end;
        model.years = state.years;
        model.year_energy = state.year_energy;
        Ok(model)
    }

    /// The bytes that the run allocates on the heap.
    pub fn heap_bytes(&self) -> u64 {
        let f64s = [
            &self.height_m,
            &self.temperature,
            &self.ground,
            &self.ground_a,
            &self.ground_r,
            &self.ground_f,
            &self.ice,
            &self.ice_fraction,
            &self.lead_q,
            &self.lead_dq,
            &self.snow,
            &self.sun,
            &self.h,
            &self.dh,
            &self.diag,
            &self.rhs,
            &self.delta,
            &self.lap,
            &self.out_t,
            &self.out_ice,
        ]
        .iter()
        .map(|v| v.capacity())
        .sum::<usize>();
        let bands = (self.band_height_m.capacity() + self.band_relief_m.capacity())
            * size_of::<[f64; SNOW_BANDS]>();
        let own = f64s * 8
            + bands
            + self.land.capacity()
            + self.water.capacity() * size_of::<Water>()
            + self.years.capacity() * size_of::<YearSummary>();
        own as u64
            + self.grid.heap_bytes()
            + self.solver.heap_bytes()
            + self.ocean.heap_bytes()
            + self.means.heap_bytes()
    }
}

/// True for each cell of `grid` that is land in `world`.
pub fn land_cells(world: &World, grid: &Grid) -> Vec<bool> {
    sample_terrain(world, grid).land
}

/// The land of each cell, the mean height of its land, and the bands of
/// height of its land, from the terrain texels in the cell.
struct CellTerrain {
    land: Vec<bool>,
    height_m: Vec<f64>,
    band_height_m: Vec<[f64; SNOW_BANDS]>,
    band_relief_m: Vec<[f64; SNOW_BANDS]>,
}

/// A cell is land if half of its texels or more are at or above the sea
/// level. Each band is a quarter of the land texels of the cell, from the
/// lowest to the highest.
fn sample_terrain(world: &World, grid: &Grid) -> CellTerrain {
    let terrain = &world.terrain;
    let big = terrain.heights.face_size();
    let n = grid.n();
    let sea = terrain.level(terrain.sea_level_m);
    let mut out = CellTerrain {
        land: Vec::with_capacity(grid.len()),
        height_m: Vec::with_capacity(grid.len()),
        band_height_m: Vec::with_capacity(grid.len()),
        band_relief_m: Vec::with_capacity(grid.len()),
    };
    let span = |c: usize| {
        let lo = c * big / n;
        (lo, ((c + 1) * big / n).max(lo + 1))
    };
    let mut texels = Vec::new();
    let mut meters = Vec::new();
    for face in 0..FACES {
        for y in 0..n {
            for x in 0..n {
                let (x0, x1) = span(x);
                let (y0, y1) = span(y);
                texels.clear();
                terrain
                    .heights
                    .read_rect(face, TexelRect { x0, y0, x1, y1 }, &mut texels);
                meters.clear();
                meters.extend(
                    texels
                        .iter()
                        .filter(|&&l| l >= sea)
                        .map(|&l| terrain.meters(l) - terrain.sea_level_m),
                );
                let is_land = 2 * meters.len() >= texels.len();
                let mut heights = [0.0; SNOW_BANDS];
                let mut reliefs = [0.0; SNOW_BANDS];
                let mut mean = 0.0;
                if is_land {
                    meters.sort_by(f64::total_cmp);
                    let k = meters.len();
                    mean = meters.iter().sum::<f64>() / k as f64;
                    for b in 0..SNOW_BANDS {
                        let lo = b * k / SNOW_BANDS;
                        let hi = ((b + 1) * k / SNOW_BANDS).max(lo + 1).min(k);
                        let lo = lo.min(hi - 1);
                        let part = &meters[lo..hi];
                        let m = part.iter().sum::<f64>() / part.len() as f64;
                        let v =
                            part.iter().map(|z| (z - m) * (z - m)).sum::<f64>() / part.len() as f64;
                        heights[b] = m.max(0.0);
                        reliefs[b] = v.sqrt();
                    }
                }
                out.land.push(is_land);
                out.height_m.push(mean.max(0.0));
                out.band_height_m.push(heights);
                out.band_relief_m.push(reliefs);
            }
        }
    }
    out
}
