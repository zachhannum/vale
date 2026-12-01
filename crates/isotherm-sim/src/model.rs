//! The energy balance model of tier 1.
//!
//! Each cell has a temperature at sea level. A sea cell has an ice
//! thickness, and a land cell has a snow mass.
//! Each step solves the energy balance of all cells together with one
//! linearized backward Euler step, so a step of any length is stable.

use isotherm_fields::{Means, Output};
use isotherm_world::{Atmosphere, World};

use crate::air::Air;
use crate::budget::{Budget, Term};
use crate::circulation::{Circulation, east_north};
use crate::grid::{Grid, dot};
use crate::humidity::Humidity;
use crate::ledger::Ledger;
use crate::ocean::{Ocean, Water};
use crate::progress::{RunEnd, YearSummary};
use crate::setup::{Setup, State};
pub use crate::setup::{cell_heights, land_cells};
use crate::solver::Solver;
use crate::sun::insolation;
use crate::water::{self, DAY_S, WaterState};
use crate::{STEPS_PER_MONTH, STEPS_PER_YEAR};

/// The Stefan–Boltzmann constant, in W/(m² K⁴).
pub const SIGMA: f64 = 5.670_374e-8;

/// The version of the state of a run. A saved run of another version does
/// not open.
pub const MODEL_VERSION: u32 = 9;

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
    /// The gas constant of dry air, in J/(kg K), and the temperature at sea
    /// level of the standard atmosphere, in K.
    pub gas_constant: f64,
    pub standard_temperature_k: f64,
    /// The depth of the air that the ground warms or cools, in m. A band of
    /// height above the mean height of its cell takes less of the
    /// difference between the surface air and the free air.
    pub surface_layer_m: f64,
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
    /// The share of the heat that the currents carry, 1 for all of it.
    pub current_heat: f64,
    /// The water that sinks to the deep sea in each hemisphere, in m³/s.
    pub overturning_m3_s: f64,
    /// The largest factor of the diffusivity from a slow rotation.
    pub max_rotation_factor: f64,
    /// The rotation rate of the Earth, in rad/s.
    pub omega0: f64,
    /// The gravity of the Earth, in m/s².
    pub g0: f64,
    /// The depth of the column of humid air, `H_q`, in m. The column holds
    /// `ρ_a H_q q` of water.
    pub humidity_depth_m: f64,
    /// The depth of the air that carries the humidity with the surface
    /// wind, `H_t`, in m. The flux of water is `ρ_a H_t q u`.
    pub transport_depth_m: f64,
    /// The bulk transfer coefficient of water vapor, `C_E`.
    pub exchange: f64,
    /// The speed of the gusts about the mean wind, in m/s.
    pub gust_m_s: f64,
    /// The field capacity of the soil bucket, `W_fc`, in kg/m².
    pub field_capacity_kg: f64,
    /// The share of the field capacity above which the soil is wet.
    pub wet_share: f64,
    /// The time scale of rain, `τ_P`, in s.
    pub rain_time_s: f64,
    /// The relative humidity above which water falls.
    pub rain_humidity: f64,
    /// The factor of `ρ_a` in the upslope source of rain.
    pub orographic: f64,
    /// The critical relative humidity of clouds over still air, and its
    /// change where the air rises or sinks at much more than
    /// `cloud_speed`, in m/s.
    pub cloud_humidity: f64,
    pub cloud_humidity_shift: f64,
    pub cloud_speed: f64,
    /// The depth of the boundary layer, in m, whose convergence lifts the
    /// air at its top.
    pub boundary_layer_m: f64,
    /// The cloud of convection, `a + b ln P` with `P` in mm/day, and its
    /// largest value.
    pub convective_cloud: [f64; 2],
    pub max_convective_cloud: f64,
    /// The share of the light that one pass through clear air reflects.
    /// `air_reflectance` is the reflection at the cloud cover `mean_cloud`.
    pub clear_reflectance: f64,
    pub mean_cloud: f64,
    /// The infrared optical depth of a full cloud cover. The optical depth
    /// is `cloud_tau (c − mean_cloud)` above that of tier 1.
    pub cloud_tau: f64,
    /// The temperatures at which the growing season starts and is full,
    /// in K.
    pub growing_k: [f64; 2],
    /// The largest leaf area index.
    pub lai_max: f64,
    /// The time scales of the leaves and of the canopy, in s.
    pub lai_time_s: f64,
    pub canopy_time_s: f64,
    /// The extinction coefficient of light in the leaves.
    pub light_extinction: f64,
    /// The albedo of a canopy, in the visible band and in the infrared
    /// band.
    pub albedo_canopy: [f64; 2],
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
            new_ice_m: 1.48,
            max_ice_fraction: 0.89,
            snow_density: 330.0,
            snow_conductivity: 0.31,
            snow_cover_m: 0.02,
            albedo_sea: [0.06, 0.06],
            albedo_land: [0.10, 0.30],
            albedo_snow: [0.96, 0.68],
            albedo_ice: [0.73, 0.33],
            air_reflectance: 0.264,
            air_absorption: 0.25,
            gas_constant: 287.053,
            standard_temperature_k: 288.15,
            surface_layer_m: 1000.0,
            rain_snow_k: 274.15,
            temperature_sd_k: 4.5,
            degree_day_snow: 3.0 / 86_400.0,
            max_snow_kg: 1000.0,
            lapse_k_per_m: 6.5e-3,
            ground_exchange: 13.7,
            ground_wetness: 0.25,
            screen_weight: 0.55,
            tau0: 0.276,
            k_co2: 5.35 / 110.0,
            k_ch4: 1.14 / 110.0,
            k_h2o: 0.25,
            q_ref: 1e-3,
            co2_ref_ppm: 280.0,
            ch4_ref_ppm: 0.722,
            pressure_exponent: 2.0,
            d0: 0.88e6,
            ocean_diffusivity: 3.6e4,
            eddy_exponent: 2.6,
            reference_gradient: 6.3e-6,
            current_heat: 1.0,
            overturning_m3_s: 17.2e6,
            max_rotation_factor: 100.0,
            omega0: 7.292e-5,
            g0: 9.81,
            humidity_depth_m: 2000.0,
            transport_depth_m: 820.0,
            exchange: 1.3e-3,
            gust_m_s: 5.0,
            field_capacity_kg: 150.0,
            wet_share: 0.75,
            rain_time_s: 7200.0,
            rain_humidity: 0.81,
            orographic: 1.0,
            cloud_humidity: 0.25,
            cloud_humidity_shift: 0.1,
            cloud_speed: 0.01,
            boundary_layer_m: 1500.0,
            convective_cloud: [0.245, 0.125],
            max_convective_cloud: 0.8,
            clear_reflectance: 0.107,
            mean_cloud: 0.6,
            cloud_tau: 0.59,
            growing_k: [271.15, 278.15],
            lai_max: 6.0,
            lai_time_s: 21.0 * 86_400.0,
            canopy_time_s: 365.0 * 86_400.0,
            light_extinction: 0.5,
            albedo_canopy: [0.05, 0.23],
        }
    }

    /// The lapse rate on a planet with the surface gravity `g`, in K/m.
    pub fn lapse(&self, g: f64) -> f64 {
        self.lapse_k_per_m * g / self.g0
    }

    /// The share of the mass of the air that is above the height `z`, in m,
    /// in the troposphere of a standard atmosphere with the lapse rate
    /// `lapse`, in K/m, on a planet with the surface gravity `g`.
    pub fn air_mass_above(&self, z: f64, lapse: f64, g: f64) -> f64 {
        let t0 = self.standard_temperature_k;
        let base = (1.0 - lapse * z.max(0.0) / t0).max(0.0);
        base.powf(g / (self.gas_constant * lapse))
    }

    /// The albedo of a surface at the top of the atmosphere, with the share
    /// `visible` of the light in the visible band.
    pub fn albedo(&self, surface: [f64; 2], visible: f64) -> f64 {
        self.albedo_under(surface, visible, 1.0)
    }

    /// The albedo of a surface under the share `mass` of the air of sea
    /// level. The air reflects and absorbs in proportion to its mass.
    pub fn albedo_under(&self, surface: [f64; 2], visible: f64, mass: f64) -> f64 {
        self.albedo_through(surface, visible, mass, self.air_reflectance)
    }

    /// The albedo of a surface under the share `mass` of the air of sea
    /// level, whose full mass reflects the share `reflection` of the light.
    pub fn albedo_through(
        &self,
        surface: [f64; 2],
        visible: f64,
        mass: f64,
        reflection: f64,
    ) -> f64 {
        let r = reflection * mass;
        let t = 1.0 - r - self.air_absorption * mass;
        let band = |a: f64| r + a * t * t / (1.0 - a * r);
        visible * band(surface[0]) + (1.0 - visible) * band(surface[1])
    }

    /// The share of the light of the star at the top of the atmosphere that
    /// a surface absorbs, with the share `visible` in the visible band, from
    /// the same single layer as [`Params::albedo`].
    pub fn ground_share(&self, surface: [f64; 2], visible: f64) -> f64 {
        self.ground_share_under(surface, visible, 1.0)
    }

    /// The share of the light that a surface absorbs under the share `mass`
    /// of the air of sea level.
    pub fn ground_share_under(&self, surface: [f64; 2], visible: f64, mass: f64) -> f64 {
        self.ground_share_through(surface, visible, mass, self.air_reflectance)
    }

    /// The share of the light that a surface absorbs under the share `mass`
    /// of the air of sea level, whose full mass reflects the share
    /// `reflection` of the light.
    pub fn ground_share_through(
        &self,
        surface: [f64; 2],
        visible: f64,
        mass: f64,
        reflection: f64,
    ) -> f64 {
        let r = reflection * mass;
        let t = 1.0 - r - self.air_absorption * mass;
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
pub fn erfc(x: f64) -> f64 {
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
pub fn saturation(t: f64, pressure_pa: f64) -> (f64, f64) {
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
    /// The streamfunction of the currents of the sea, in m³/s, as the last
    /// month that ended solved it.
    pub streamfunction: Vec<f64>,
    /// The state of the air: the zonal model, then the interface of the
    /// damped mode. Empty in an older world file.
    pub air: Vec<f64>,
    /// The key of the settings that the run started with. The model keeps
    /// it and does not read it.
    pub settings_key: u64,
    pub end: Option<RunEnd>,
    /// The global means of each finished year.
    pub years: Vec<YearSummary>,
    /// The sums over the steps of the current year of the global means of
    /// the absorbed light and of the outgoing infrared, in W/m².
    pub year_energy: [f64; 2],
    /// The water of the run. Empty grids: the run starts its water from
    /// the start of a run.
    pub water: WaterState,
}

impl RunState {
    /// A copy of the state and the bookkeeping of a run, with no water.
    pub fn from_parts(
        face_size: usize,
        state: &State,
        ledger: &Ledger,
        streamfunction: &[f64],
        air: &[f64],
    ) -> RunState {
        RunState {
            face_size,
            step: ledger.step,
            temperature_k: state.temperature.clone(),
            ground_k: state.ground.clone(),
            ice_m: state.ice.clone(),
            ice_fraction: state.ice_fraction.clone(),
            snow_kg: state.snow.clone(),
            means: ledger.means.clone(),
            streamfunction: streamfunction.to_vec(),
            air: air.to_vec(),
            settings_key: ledger.settings_key,
            end: ledger.end,
            years: ledger.years.clone(),
            year_energy: ledger.year_energy,
            water: WaterState::default(),
        }
    }

    /// The same state with the water `water`.
    pub fn with_water(self, water: WaterState) -> RunState {
        RunState { water, ..self }
    }

    /// The state and the bookkeeping of a run on a grid of `cells` cells,
    /// or an error if the saved run does not fit the grid. The caller takes
    /// the streamfunction and the air first.
    pub fn into_parts(self, cells: usize) -> Result<(State, Ledger), String> {
        let n = self.face_size;
        if n < 2 {
            return Err(format!("A grid of {n} cells is too small."));
        }
        let fits = self.temperature_k.len() == cells
            && self.ground_k.len() == cells
            && self.ice_m.len() == cells
            && self.ice_fraction.len() == cells
            && self.snow_kg.len() == cells * SNOW_BANDS
            && self.streamfunction.len() == crate::grid::FACES * crate::gyre::face_size(n).pow(2)
            && self.means.outputs() == Output::ALL
            && self.means.fields().iter().all(|f| f.face_size == n);
        if !fits {
            return Err("The saved run does not match its grid.".to_owned());
        }
        let state = State {
            temperature: self.temperature_k,
            ground: self.ground_k,
            ice: self.ice_m,
            ice_fraction: self.ice_fraction,
            snow: self.snow_kg,
        };
        let ledger = Ledger {
            means: self.means,
            step: self.step,
            settings_key: self.settings_key,
            end: self.end,
            years: self.years,
            year_energy: self.year_energy,
        };
        Ok((state, ledger))
    }

    pub fn heap_bytes(&self) -> u64 {
        ((self.temperature_k.capacity()
            + self.ground_k.capacity()
            + self.ice_m.capacity()
            + self.ice_fraction.capacity()
            + self.snow_kg.capacity()
            + self.streamfunction.capacity()
            + self.air.capacity())
            * 8) as u64
            + self.water.heap_bytes()
            + self.means.heap_bytes()
            + (self.years.capacity() * size_of::<YearSummary>()) as u64
    }
}

/// The bands of height of the land of each cell, each with its own snow.
pub const SNOW_BANDS: usize = 4;

/// The V-cycles of the diffusion of the humidity in each step. The solve
/// finds the change of one step, which needs less precision than the
/// energy balance.
pub const HUMIDITY_CYCLES: usize = 3;

/// The f64 buffers of a model for each cell, other than the solver.
pub const F64_PER_CELL: usize = 37 + 3 * SNOW_BANDS + crate::humidity::F64_PER_CELL;

/// The parts of a run that a start or a restore makes.
struct Parts {
    state: State,
    moisture: WaterState,
    ledger: Ledger,
    circulation: Circulation,
    humidity: Humidity,
    air: Air,
    /// True if the air starts from a spin-up.
    spin_up_air: bool,
}

/// A run of the model on one world, on the CPU.
pub struct Model {
    setup: Setup,
    state: State,
    ledger: Ledger,
    grid: Grid,
    solver: Solver,
    ocean: Ocean,
    circulation: Circulation,
    air: Air,
    humidity: Humidity,
    /// The water of each cell.
    moisture: WaterState,
    /// The precipitation, the snowfall, and the runoff of each cell, in
    /// kg/(m² s) in a step and in mm/day after it, and its cloud cover.
    precip: Vec<f64>,
    snowfall: Vec<f64>,
    runoff: Vec<f64>,
    cloud: Vec<f64>,
    water: Vec<Water>,
    /// The diffusivity of each hemisphere in the last step, north first,
    /// in m²/s.
    eddy: [f64; 2],
    /// The terms of the energy balance of the ground of each land cell in
    /// a step: `a_g δT_g = r_g − f_a δT`.
    ground_a: Vec<f64>,
    ground_r: Vec<f64>,
    ground_f: Vec<f64>,
    /// The heat that the open water between the floes gives to the air in
    /// a step, `q + q' δT`, in W/m².
    lead_q: Vec<f64>,
    lead_dq: Vec<f64>,
    sun: Vec<f64>,
    h: Vec<f64>,
    dh: Vec<f64>,
    diag: Vec<f64>,
    rhs: Vec<f64>,
    delta: Vec<f64>,
    lap: Vec<f64>,
    out_t: Vec<f64>,
    out_ice: Vec<f64>,
    /// The outputs of the circulation: the pressure, the wind and the
    /// current east and north, and the temperature of the sea.
    out_circulation: [Vec<f64>; 6],
    iterations: usize,
    /// The energy budget of each column, if the run keeps one.
    budget: Option<Box<Budget>>,
}

impl Model {
    /// A run that starts at the local radiative balance of each cell.
    pub fn new(world: &World, face_size: usize) -> Model {
        Model::with_params(world, face_size, Params::earth())
    }

    pub fn with_params(world: &World, face_size: usize, params: Params) -> Model {
        let grid = Grid::new(face_size);
        let setup = Setup::new(world, &grid, params);
        let state = setup.initial_state(&grid);
        let moisture = setup.initial_water(&state);
        let circulation = Circulation::new(&grid, &setup, &state.temperature);
        let humidity = Humidity::new(&grid, &setup, None);
        let air = Air::new(&grid, &setup);
        let parts = Parts {
            state,
            moisture,
            ledger: Ledger::new(face_size),
            circulation,
            humidity,
            air,
            spin_up_air: true,
        };
        Model::build(grid, setup, parts)
    }

    fn build(grid: Grid, setup: Setup, parts: Parts) -> Model {
        let Parts {
            state,
            moisture,
            ledger,
            circulation,
            humidity,
            air,
            spin_up_air,
        } = parts;
        let n = grid.len();
        let zeros = || vec![0.0; n];
        let mut model = Model {
            circulation,
            air,
            humidity,
            moisture,
            precip: zeros(),
            snowfall: zeros(),
            runoff: zeros(),
            cloud: zeros(),
            out_circulation: std::array::from_fn(|_| zeros()),
            solver: Solver::new(&grid),
            ocean: Ocean::new(&grid),
            water: vec![Water::Land; n],
            eddy: [setup.base_diffusivity; 2],
            ground_a: zeros(),
            ground_r: zeros(),
            ground_f: zeros(),
            lead_q: zeros(),
            lead_dq: zeros(),
            sun: zeros(),
            h: zeros(),
            dh: zeros(),
            diag: zeros(),
            rhs: zeros(),
            delta: zeros(),
            lap: zeros(),
            out_t: zeros(),
            out_ice: zeros(),
            iterations: 0,
            budget: None,
            setup,
            state,
            ledger,
            grid,
        };
        if spin_up_air {
            model.spin_up_air();
        }
        model
    }

    /// Starts to keep the energy budget of each column, from the next step.
    pub fn track_budget(&mut self) {
        self.budget = Some(Box::new(Budget::new(self.grid.len())));
    }

    /// The energy budget of each column, if the run keeps one.
    pub fn budget(&self) -> Option<&Budget> {
        self.budget.as_deref()
    }

    pub fn budget_mut(&mut self) -> Option<&mut Budget> {
        self.budget.as_deref_mut()
    }

    /// The energy of the column of cell `i`, in J/m², for the budget.
    fn column_energy(&self, i: usize) -> f64 {
        let s = &self.setup;
        let p = &s.params;
        let st = &self.state;
        let t = st.temperature[i];
        if s.land[i] {
            s.air_capacity * t + p.land_capacity * st.ground[i]
        } else if st.ice[i] > 0.0 {
            s.air_capacity * t + p.ocean_capacity * p.freezing_k
                - p.ice_density * p.fusion * st.ice[i]
        } else {
            (s.air_capacity + p.ocean_capacity) * t
        }
    }

    /// Sets the sea-level surface air temperature of each cell in `lap`.
    fn sea_level_air(&mut self) {
        let s = &self.setup;
        for i in 0..self.grid.len() {
            self.lap[i] = s.surface_air_k(&self.state, i) + s.lapse * s.height_m[i];
        }
    }

    /// Spins up the air from the state of the run.
    fn spin_up_air(&mut self) {
        self.sea_level_air();
        self.update_eddy_diffusivity();
        self.air.spin_up(&self.grid, &self.setup, &self.lap);
    }

    /// Sets the diffusivity of each hemisphere from the gradient of the
    /// temperature between 25° and 55° of latitude, after the form of Lu et
    /// al. (2022), Eq. 2, with a tuned exponent.
    fn update_eddy_diffusivity(&mut self) {
        let s = &self.setup;
        let p = &s.params;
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
            sums[k][0] += self.state.temperature[i] * w;
            sums[k][1] += w;
        }
        let distance = 20f64.to_radians() * s.radius_m;
        let mut factor = [1.0; 2];
        for h in 0..2 {
            let warm = sums[2 * h][0] / sums[2 * h][1];
            let cold = sums[2 * h + 1][0] / sums[2 * h + 1][1];
            let gradient = (warm - cold).abs() / distance;
            let d = s.base_diffusivity * (gradient / p.reference_gradient).powf(p.eddy_exponent);
            self.eddy[h] = d.min(s.max_diffusivity);
            factor[h] = self.eddy[h] / s.base_diffusivity;
        }
        self.solver.set_hemispheres(factor[0], factor[1]);
    }

    /// Diffuses the heat of the mixed layer between the sea cells. The heat
    /// that reaches a cell under ice melts the ice from below.
    fn transport_ocean_heat(&mut self) {
        let s = &self.setup;
        let p = &s.params;
        let st = &mut self.state;
        let n = self.grid.len();
        let capacity = s.air_capacity + p.ocean_capacity;
        for i in 0..n {
            self.water[i] = if s.land[i] {
                Water::Land
            } else if st.ice[i] > 0.0 {
                Water::Frozen
            } else {
                Water::Open
            };
            self.lap[i] = capacity;
        }
        let mut before = self
            .budget
            .as_ref()
            .map(|_| (st.temperature.clone(), vec![0.0; n]));
        if s.ocean_conductance > 0.0 {
            self.ocean.diffuse(
                &self.grid,
                &self.water,
                s.ocean_conductance,
                &self.lap,
                s.dt,
                p.freezing_k,
                &mut st.temperature,
                &mut self.rhs,
            );
        } else {
            self.rhs.fill(0.0);
        }
        if let (Some(b), Some((t0, _))) = (self.budget.as_deref_mut(), before.as_mut()) {
            for i in 0..n {
                let flux = match self.water[i] {
                    Water::Land => 0.0,
                    Water::Open => (st.temperature[i] - t0[i]) * capacity / s.dt,
                    Water::Frozen => self.rhs[i],
                };
                b.add(i, Term::OceanDiffusion, flux);
                t0[i] = st.temperature[i];
            }
        }
        if let Some((_, h0)) = before.as_mut() {
            h0.copy_from_slice(&self.rhs);
        }
        self.circulation.advect(
            &self.grid,
            &self.water,
            p.freezing_k,
            capacity,
            s.dt,
            &mut st.temperature,
            &mut self.rhs,
        );
        if let (Some(b), Some((t0, h0))) = (self.budget.as_deref_mut(), before.as_ref()) {
            for i in 0..n {
                let flux = match self.water[i] {
                    Water::Land => 0.0,
                    Water::Open => (st.temperature[i] - t0[i]) * capacity / s.dt,
                    Water::Frozen => self.rhs[i] - h0[i],
                };
                b.add(i, Term::OceanAdvection, flux);
            }
        }
        if let Some((t0, h0)) = before.as_mut() {
            t0.copy_from_slice(&st.temperature);
            h0.copy_from_slice(&self.rhs);
        }
        if p.overturning_m3_s > 0.0 {
            self.circulation.overturn(
                &self.grid,
                s,
                &self.water,
                &mut st.temperature,
                &mut self.rhs,
            );
        }
        if let (Some(b), Some((t0, h0))) = (self.budget.as_deref_mut(), before.as_ref()) {
            for i in 0..n {
                let flux = match self.water[i] {
                    Water::Land => 0.0,
                    Water::Open => (st.temperature[i] - t0[i]) * capacity / s.dt,
                    Water::Frozen => self.rhs[i] - h0[i],
                };
                b.add(i, Term::Overturning, flux);
            }
        }
        let latent = p.ice_density * p.fusion;
        for i in 0..n {
            if self.water[i] != Water::Frozen {
                continue;
            }
            let melt = s.dt * self.rhs[i] / latent;
            let ice = st.ice[i];
            if melt >= ice {
                st.ice[i] = 0.0;
                st.ice_fraction[i] = 0.0;
                st.temperature[i] = p.freezing_k + (melt - ice) * latent / capacity;
            } else {
                let a = st.ice_fraction[i];
                st.ice_fraction[i] = (a - a / (2.0 * ice) * melt).max(1e-3);
                st.ice[i] = ice - melt;
            }
        }
    }

    /// Sets the pressure and the wind from the surface air temperature at
    /// the start of the step, the rates of the transport of the humidity,
    /// and the precipitation and the cloud cover of each cell.
    fn start_water(&mut self) {
        let n = self.grid.len();
        self.sea_level_air();
        self.update_eddy_diffusivity();
        let s = &self.setup;
        self.air.step(&self.grid, s, &self.lap);
        let wind = self.air.wind();
        self.humidity.prepare(&self.grid, s, wind);
        let p = &s.params;
        let ps = s.atmosphere.surface_pressure_pa;
        let divergence = self.humidity.divergence();
        for i in 0..n {
            let q = self.moisture.humidity[i];
            let ta = self.state.temperature[i] - s.lapse * s.height_m[i];
            let qs = saturation(ta, ps).0;
            let upslope = dot(wind[i], s.slope[i]);
            let column = s.column(i);
            let precip = water::precipitation(p, q, qs, upslope, column, s.air_density, s.dt);
            let rise = upslope - p.boundary_layer_m * divergence[i];
            self.precip[i] = precip;
            self.cloud[i] = water::cloud_cover(p, q / qs, rise, precip);
        }
    }

    /// Advances the run by one step.
    #[allow(clippy::needless_range_loop)]
    pub fn step(&mut self) {
        let n = self.grid.len();
        let dt = self.setup.dt;
        let t0 = self.ledger.step as f64 * dt;
        insolation(&self.setup.sky, &self.grid, t0, dt, &mut self.sun);
        self.start_water();
        if let Some(mut b) = self.budget.take() {
            for i in 0..n {
                b.energy[i] = self.column_energy(i);
            }
            self.budget = Some(b);
        }
        let s = &self.setup;
        let st = &mut self.state;
        let p = s.params.clone();
        let ps = s.atmosphere.surface_pressure_pa;
        let (mut absorbed, mut outgoing) = (0.0, 0.0);
        for i in 0..n {
            let t = st.temperature[i];
            // The outgoing infrared comes from the free air above the cell.
            let ts = t - s.lapse * s.height_m[i];
            let ice = st.ice[i];
            let cloud = self.cloud[i];
            let optics = s.optics(st, i, cloud, self.moisture.canopy[i]);
            let albedo = optics.albedo;
            let (olr, dolr) = s.cloudy_olr(ts, cloud);
            let area = self.grid.area(i);
            absorbed += self.sun[i] * (1.0 - albedo) * area;
            let outgoing_before = outgoing;
            outgoing += olr * area;
            let (qs, dqs) = saturation(t, ps);
            self.h[i] = p.cp * t + p.lv * p.relative_humidity * qs;
            self.dh[i] = p.cp + p.lv * p.relative_humidity * dqs;
            // The ground and the floes have their own balance, so only open
            // water adds to the heat capacity of the air.
            let surface = if s.land[i] || ice > 0.0 {
                0.0
            } else {
                p.ocean_capacity
            };
            let mut net = self.sun[i] * (1.0 - albedo) - olr;
            let mut diag = (s.air_capacity + surface) / dt + dolr;
            if s.land[i] {
                // The ground takes its share of the light and gives heat to
                // the air. Its balance is solved for each cell and folded
                // into the balance of the air.
                let to_ground = self.sun[i] * optics.ground;
                let tg = st.ground[i];
                let wetness = p.ground_wetness * water::wetness(&p, self.moisture.soil[i]);
                let (flux, fg, fa) = s.ground_flux(tg, ts, wetness);
                let (w, wg, wa) = s.window(tg, ts);
                let a = p.land_capacity / dt + fg + wg;
                let rg = to_ground - flux - w;
                net += flux - to_ground + fg * rg / a;
                diag += -fa + fg * (fa + wa) / a;
                outgoing += w * area;
                self.ground_a[i] = a;
                self.ground_r[i] = rg;
                self.ground_f[i] = fa + wa;
            }
            if !s.land[i] && ice > 0.0 {
                // The surface of the floes has no heat capacity. It takes
                // its share of the light and the heat that the ice conducts
                // from the water at the freezing point, and it gives heat to
                // the air. Its balance is folded into the balance of the air.
                let a = st.ice_fraction[i];
                let k = s.floe_conductance(st, i);
                let light = self.sun[i] * optics.ground;
                let tsurf = st.ground[i].min(p.melting_k);
                let (flux, fg, fa) = s.ground_flux(tsurf, ts, 1.0);
                let (w, wg, wa) = s.window(tsurf, ts);
                let ai = k + fg + wg;
                let ri = light + k * (p.freezing_k - tsurf) - flux - w;
                if tsurf + ri / ai >= p.melting_k {
                    // A melting surface stays at the melting point.
                    let (flux, _, fa) = s.ground_flux(p.melting_k, ts, 1.0);
                    let (w, _, wa) = s.window(p.melting_k, ts);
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
                let water = self.sun[i] * optics.sea;
                let (flux, _, fa) = s.ground_flux(p.freezing_k, ts, 1.0);
                let (w, _, wa) = s.window(p.freezing_k, ts);
                net += (1.0 - a) * (flux - water);
                diag -= (1.0 - a) * fa;
                outgoing += (1.0 - a) * w * area;
                self.lead_q[i] = (1.0 - a) * (flux + w - water);
                self.lead_dq[i] = (1.0 - a) * (fa + wa);
            }
            self.diag[i] = diag;
            self.rhs[i] = net;
            if let Some(b) = self.budget.as_deref_mut() {
                b.add(i, Term::Absorbed, self.sun[i] * (1.0 - albedo));
                b.add(i, Term::Outgoing, -(outgoing - outgoing_before) / area);
                b.scratch2[i] = dolr;
            }
        }
        let s = &self.setup;
        let st = &mut self.state;
        self.solver.stencil().apply(&self.h, &mut self.lap);
        for (r, l) in self.rhs.iter_mut().zip(&self.lap) {
            *r += s.diffusion * l;
        }
        self.iterations = self.solver.solve(
            &self.grid,
            &self.diag,
            s.diffusion,
            &self.dh,
            &self.rhs,
            &mut self.delta,
        );
        if let Some(b) = self.budget.as_deref_mut() {
            for i in 0..n {
                b.scratch[i] = self.dh[i] * self.delta[i];
            }
            // The air term is the Laplacian of the moist static energy at
            // the end of the step, as the implicit solve applies it.
            let mut l = vec![0.0; n];
            self.solver.stencil().apply(&b.scratch, &mut l);
            for i in 0..n {
                let air = self.setup.diffusion * (self.lap[i] + l[i]);
                b.add(i, Term::Air, air);
                b.add(i, Term::Outgoing, -b.scratch2[i] * self.delta[i]);
            }
        }
        let latent = p.ice_density * p.fusion;
        let wind = self.air.wind();
        let mo = &mut self.moisture;
        for i in 0..n {
            let mut t = st.temperature[i] + self.delta[i];
            let precip = self.precip[i];
            let speed = dot(wind[i], wind[i]).sqrt();
            if !s.land[i] {
                let mut ice = st.ice[i];
                let mut a = st.ice_fraction[i];
                // The air over open water, for the share of snow.
                let mut air = t;
                if ice > 0.0 {
                    let k = s.floe_conductance(st, i);
                    let light = self.sun[i] * s.optics(st, i, self.cloud[i], 0.0).ground;
                    let mut grow;
                    let mut tsurf = p.melting_k;
                    if self.ground_a[i].is_infinite() {
                        // The surface melts with the heat that it does not
                        // give to the air or conduct, first the snow and
                        // then the ice.
                        let flux = self.ground_r[i] + self.ground_f[i] * self.delta[i];
                        let surplus = (light + k * (p.freezing_k - p.melting_k) - flux).max(0.0);
                        let mut melt = dt * surplus / p.fusion;
                        let snow = melt.min(st.snow[i * SNOW_BANDS]);
                        st.snow[i * SNOW_BANDS] -= snow;
                        melt -= snow;
                        grow = dt * a * k * (p.freezing_k - p.melting_k) / latent
                            - a * melt * p.fusion / latent;
                        st.ground[i] = p.melting_k;
                    } else {
                        tsurf = st.ground[i].min(p.melting_k)
                            + (self.ground_r[i] - self.ground_f[i] * self.delta[i])
                                / self.ground_a[i];
                        tsurf = tsurf.min(p.melting_k);
                        // Growth at the base of the floes, from the
                        // conduction through them.
                        grow = dt * a * k * (p.freezing_k - tsurf) / latent;
                        st.ground[i] = tsurf;
                    }
                    // Snow falls on the floes.
                    air = s.screen(t, tsurf);
                    let snow = &mut st.snow[i * SNOW_BANDS];
                    *snow = (*snow + dt * precip * p.snow_share(air)).min(p.max_snow_kg);
                    // The open water freezes, or its heat melts the floes.
                    let lead = dt * (self.lead_q[i] + self.lead_dq[i] * self.delta[i]) / latent;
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
                        st.snow[i * SNOW_BANDS] = 0.0;
                        t = p.freezing_k + left / (s.air_capacity + p.ocean_capacity);
                    } else {
                        a = a.clamp((ice / p.new_ice_m).min(1e-3), p.max_ice_fraction);
                        a = a.max(1e-3);
                    }
                } else if t < p.freezing_k {
                    let capacity = s.air_capacity + p.ocean_capacity;
                    ice = capacity * (p.freezing_k - t) / latent;
                    a = (ice / p.new_ice_m).min(p.max_ice_fraction);
                    t = p.freezing_k;
                    st.ground[i] = t;
                }
                st.ice[i] = ice;
                st.ice_fraction[i] = a;
                self.snowfall[i] = precip * p.snow_share(air);
                self.runoff[i] = 0.0;
                // The open water evaporates.
                let sst = if ice > 0.0 { p.freezing_k } else { t };
                let rate = water::evaporation_rate(&p, speed, 1.0 - a, s.evaporation_factor);
                let qs = saturation(sst, ps).0;
                let q = mo.humidity[i];
                (mo.humidity[i], _) = water::column_step(q, qs, rate, precip, s.column(i), dt);
            } else {
                let mut tg = st.ground[i]
                    + (self.ground_r[i] - self.ground_f[i] * self.delta[i]) / self.ground_a[i];
                // The temperature of a step has a normal spread about its
                // mean, so snow can fall and melt in the same step.
                let ta = t - s.lapse * s.height_m[i];
                let ts = s.screen(ta, tg);
                let mut melted = 0.0;
                let mut spill = 0.0;
                let mut snowfall = 0.0;
                // The high bands have less water above them.
                let bands = s.band_shares(i);
                for k in 0..SNOW_BANDS {
                    let band = s.band_temperature(ta, ts, s.band_height_m[i][k] - s.height_m[i]);
                    let snow = &mut st.snow[i * SNOW_BANDS + k];
                    let share = p.snow_share(band) * bands[k];
                    let fresh = *snow + dt * precip * share;
                    let melt = (dt * p.degree_day_snow * p.positive_degrees(band)).min(fresh);
                    *snow = fresh - melt;
                    // Snow above the most that a cell keeps flows away.
                    spill += (*snow - p.max_snow_kg).max(0.0) / SNOW_BANDS as f64;
                    *snow = snow.min(p.max_snow_kg);
                    melted += melt / SNOW_BANDS as f64;
                    snowfall += precip * share / SNOW_BANDS as f64;
                }
                tg -= melted * p.fusion / p.land_capacity;
                st.ground[i] = tg;
                self.snowfall[i] = snowfall;
                // The soil gives water to the air, at most the water that it
                // holds, and the bucket runs off above its capacity.
                let soil = mo.soil[i];
                let beta = water::wetness(&p, soil);
                let inflow = dt * (precip - snowfall) + melted + spill;
                let rate =
                    water::ground_evaporation_rate(&p, beta, s.evaporation_factor, s.column(i));
                let qs = saturation(tg, ps).0;
                let q = mo.humidity[i];
                let (mut next, mut evaporation) =
                    water::column_step(q, qs, rate, precip, s.column(i), dt);
                if dt * evaporation > soil + inflow {
                    evaporation = (soil + inflow) / dt;
                    next = q + dt * (evaporation - precip) / s.column(i);
                }
                mo.humidity[i] = next.max(0.0);
                let (w, runoff) = water::bucket(&p, soil, inflow, dt * evaporation);
                mo.soil[i] = w;
                self.runoff[i] = runoff / dt;
                // The leaves follow the soil water and the temperature, and
                // the canopy follows the leaves.
                let beta = water::wetness(&p, w);
                let target = water::target_lai(&p, ts, beta);
                mo.lai[i] = water::relax(mo.lai[i], target, dt, p.lai_time_s);
                mo.canopy[i] = water::relax(mo.canopy[i], mo.lai[i], dt, p.canopy_time_s);
            }
            st.temperature[i] = t;
        }
        self.transport_ocean_heat();
        self.transport_humidity();
        let s = &self.setup;
        for i in 0..n {
            self.out_t[i] = s.surface_air_k(&self.state, i) - 273.15;
            self.out_ice[i] = s.cover(&self.state, i);
        }
        let [out_p, wind_e, wind_n, current_e, current_n, sst] = &mut self.out_circulation;
        let (pressure, wind, current) = (
            self.air.pressure(),
            self.air.wind(),
            self.circulation.current(),
        );
        // The scratch grids of the energy balance take the humidity and the
        // vegetation cover.
        let (out_q, out_veg) = (&mut self.h, &mut self.dh);
        let mo = &self.moisture;
        for i in 0..n {
            let (east, north) = east_north(self.grid.center(i));
            out_p[i] = pressure[i] / 100.0;
            wind_e[i] = dot(wind[i], east);
            wind_n[i] = dot(wind[i], north);
            current_e[i] = dot(current[i], east);
            current_n[i] = dot(current[i], north);
            sst[i] = if s.land[i] {
                0.0
            } else if self.state.ice[i] > 0.0 {
                p.freezing_k - 273.15
            } else {
                self.state.temperature[i] - 273.15
            };
            out_q[i] = mo.humidity[i] * 1000.0;
            out_veg[i] = if s.land[i] {
                water::vegetation_cover(&p, mo.lai[i])
            } else {
                0.0
            };
            self.precip[i] *= DAY_S;
            self.snowfall[i] *= DAY_S;
            self.runoff[i] *= DAY_S;
        }
        let month = self.ledger.month();
        self.ledger.means.add(
            month,
            &[
                &self.out_t,
                &self.out_ice,
                out_p,
                wind_e,
                wind_n,
                current_e,
                current_n,
                sst,
                out_q,
                &self.cloud,
                &self.precip,
                &self.snowfall,
                &mo.soil,
                out_veg,
                &self.runoff,
            ],
        );
        if (self.ledger.step + 1).is_multiple_of(u64::from(STEPS_PER_MONTH)) {
            self.circulation
                .month_end_from(&self.grid, s, &self.ledger.means);
            self.humidity.month_end(&self.grid, s, &self.ledger.means);
        }
        if let Some(mut b) = self.budget.take() {
            for i in 0..n {
                let change = (self.column_energy(i) - b.energy[i]) / dt;
                b.add(i, Term::Storage, change);
            }
            b.steps += 1;
            self.budget = Some(b);
        }
        self.ledger.add_energy(absorbed, outgoing);
        let (state, moisture, air) = (&self.state, &self.moisture, &self.air);
        self.ledger.end_step(self.grid.areas(), || {
            state.is_healthy() && moisture.is_healthy() && air.is_healthy()
        });
    }

    /// Carries the humidity with the wind of the step, and diffuses it with
    /// the diffusivity of the eddies of each hemisphere, through the
    /// multigrid of the energy balance.
    fn transport_humidity(&mut self) {
        let s = &self.setup;
        self.humidity
            .advect(&self.grid, &s.air_mass, s.dt, &mut self.moisture.humidity);
        // `dq/dt = K ∇²(q + dq)`. A factor on all cells then keeps the
        // water `Σ A m q`.
        let c = s.base_diffusivity / (s.radius_m * s.radius_m);
        let q = &self.moisture.humidity;
        self.solver.stencil().apply(q, &mut self.lap);
        for i in 0..self.grid.len() {
            self.rhs[i] = c * self.lap[i];
            self.diag[i] = 1.0 / s.dt;
        }
        self.dh.fill(1.0);
        self.solver.solve_in(
            &self.grid,
            &self.diag,
            c,
            &self.dh,
            &self.rhs,
            &mut self.delta,
            HUMIDITY_CYCLES,
        );
        let water = |q: &[f64]| -> f64 {
            (0..q.len())
                .map(|i| self.grid.area(i) * s.air_mass[i] * q[i])
                .sum()
        };
        let before = water(&self.moisture.humidity);
        for (q, d) in self.moisture.humidity.iter_mut().zip(&self.delta) {
            *q = (*q + d).max(0.0);
        }
        let after = water(&self.moisture.humidity);
        if after > 0.0 {
            let fix = before / after;
            self.moisture.humidity.iter_mut().for_each(|q| *q *= fix);
        }
    }

    /// Advances the run by up to `steps` steps, and stops early when the
    /// run ends. Returns the steps that it took.
    pub fn run(&mut self, steps: u64) -> u64 {
        for k in 0..steps {
            if self.ledger.end.is_some() {
                return k;
            }
            self.step();
        }
        steps
    }

    /// Why the run stopped, or `None` while it goes on.
    pub fn end(&self) -> Option<RunEnd> {
        self.ledger.end
    }

    /// The global means of each finished year.
    pub fn years(&self) -> &[YearSummary] {
        &self.ledger.years
    }

    #[cfg(test)]
    pub(crate) fn years_capacity(&self) -> usize {
        self.ledger.years.capacity()
    }

    /// The key of the settings that the run started with.
    pub fn settings_key(&self) -> u64 {
        self.ledger.settings_key
    }

    pub fn set_settings_key(&mut self, key: u64) {
        self.ledger.settings_key = key;
    }

    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    pub fn params(&self) -> &Params {
        &self.setup.params
    }

    pub fn setup(&self) -> &Setup {
        &self.setup
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn circulation(&self) -> &Circulation {
        &self.circulation
    }

    /// The wind and the pressure at the surface.
    pub fn air(&self) -> &Air {
        &self.air
    }

    pub fn ledger(&self) -> &Ledger {
        &self.ledger
    }

    /// The length of a step, in seconds.
    pub fn dt_s(&self) -> f64 {
        self.setup.dt
    }

    pub fn step_count(&self) -> u64 {
        self.ledger.step
    }

    /// The year of the next step, from 0.
    pub fn year(&self) -> u64 {
        self.ledger.step / u64::from(STEPS_PER_YEAR)
    }

    /// The month of the next step, from 0 to 11.
    pub fn month(&self) -> usize {
        self.ledger.month()
    }

    /// The V-cycles of the last linear solve.
    pub fn iterations(&self) -> usize {
        self.iterations
    }

    pub fn means(&self) -> &Means {
        &self.ledger.means
    }

    /// The temperature at sea level of each cell, in K.
    pub fn sea_level_temperature_k(&self) -> &[f64] {
        &self.state.temperature
    }

    /// The temperature of the ground of each land cell and of the surface
    /// of the floes of each sea cell, in K.
    pub fn ground_temperature_k(&self) -> &[f64] {
        &self.state.ground
    }

    /// The share of each sea cell under ice.
    pub fn ice_fraction(&self) -> &[f64] {
        &self.state.ice_fraction
    }

    /// The diffusivity of moist static energy of each hemisphere in the
    /// last step, north first, in m²/s.
    pub fn diffusivity(&self) -> [f64; 2] {
        self.eddy
    }

    /// The thickness of the sea ice of each cell, in m.
    pub fn ice_m(&self) -> &[f64] {
        &self.state.ice
    }

    /// The snow of each band of height of each land cell, and the snow on
    /// the floes of each sea cell in its first band, in kg/m².
    pub fn snow_kg(&self) -> &[f64] {
        &self.state.snow
    }

    /// The water of each cell.
    pub fn water(&self) -> &WaterState {
        &self.moisture
    }

    /// The precipitation of each cell in the last step, in mm/day.
    pub fn precipitation_mm_day(&self) -> &[f64] {
        &self.precip
    }

    /// The snowfall of each cell in the last step, in mm/day.
    pub fn snowfall_mm_day(&self) -> &[f64] {
        &self.snowfall
    }

    /// The runoff of each land cell in the last step, in mm/day.
    pub fn runoff_mm_day(&self) -> &[f64] {
        &self.runoff
    }

    /// The cloud cover of each cell in the last step.
    pub fn cloud_cover(&self) -> &[f64] {
        &self.cloud
    }

    /// The share of each cell under snow or sea ice.
    pub fn ice_cover(&self, out: &mut [f64]) {
        for (i, out) in out.iter_mut().enumerate() {
            *out = self.setup.cover(&self.state, i);
        }
    }

    /// The mean height of the land of each cell, in m. A sea cell has 0.
    pub fn height_m(&self) -> &[f64] {
        &self.setup.height_m
    }

    pub fn land(&self) -> &[bool] {
        &self.setup.land
    }

    /// The temperature at the height of each cell, in °C.
    pub fn surface_temperature_c(&self, out: &mut [f64]) {
        for (i, out) in out.iter_mut().enumerate() {
            *out = self.setup.surface_air_k(&self.state, i) - 273.15;
        }
    }

    /// The mean of the outgoing infrared over the planet, in W/m².
    pub fn mean_olr(&self) -> f64 {
        let s = &self.setup;
        let sum: f64 = (0..self.grid.len())
            .map(|i| {
                let ts = self.state.temperature[i] - s.lapse * s.height_m[i];
                s.olr(ts).0 * self.grid.area(i)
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
        RunState::from_parts(
            self.grid.n(),
            &self.state,
            &self.ledger,
            self.circulation.streamfunction(),
            &self.air.state(),
        )
        .with_water(self.moisture.clone())
    }

    /// A run that continues a saved state on `world`.
    pub fn restore(world: &World, state: RunState) -> Result<Model, String> {
        let n = state.face_size;
        if n < 2 {
            return Err(format!("A grid of {n} cells is too small."));
        }
        let grid = Grid::new(n);
        let mut state = state;
        let psi = state.streamfunction.clone();
        let air_state = std::mem::take(&mut state.air);
        let water = std::mem::take(&mut state.water);
        let (state, ledger) = state.into_parts(grid.len())?;
        let setup = Setup::new(world, &grid, Params::earth());
        let moisture = if water.humidity.is_empty() {
            setup.initial_water(&state)
        } else if water.fits(grid.len()) {
            water
        } else {
            return Err("The saved run does not match its grid.".to_owned());
        };
        let start = setup.initial_state(&grid);
        let circulation =
            Circulation::resume(&grid, &setup, &start.temperature, &ledger.means, &psi);
        let humidity = Humidity::new(&grid, &setup, Some(&ledger.means));
        let mut air = Air::new(&grid, &setup);
        let spin_up_air = air.set_state(&air_state).is_err();
        let parts = Parts {
            state,
            moisture,
            ledger,
            circulation,
            humidity,
            air,
            spin_up_air,
        };
        Ok(Model::build(grid, setup, parts))
    }

    /// The bytes that the run allocates on the heap.
    pub fn heap_bytes(&self) -> u64 {
        let f64s = [
            &self.ground_a,
            &self.ground_r,
            &self.ground_f,
            &self.lead_q,
            &self.lead_dq,
            &self.sun,
            &self.h,
            &self.dh,
            &self.diag,
            &self.rhs,
            &self.delta,
            &self.lap,
            &self.out_t,
            &self.out_ice,
            &self.precip,
            &self.snowfall,
            &self.runoff,
            &self.cloud,
        ]
        .iter()
        .map(|v| v.capacity())
        .chain(self.out_circulation.iter().map(Vec::capacity))
        .sum::<usize>();
        let own = f64s * 8 + self.water.capacity() * size_of::<Water>();
        own as u64
            + self.setup.heap_bytes()
            + self.state.heap_bytes()
            + self.ledger.heap_bytes()
            + self.grid.heap_bytes()
            + self.solver.heap_bytes()
            + self.ocean.heap_bytes()
            + self.circulation.heap_bytes()
            + self.air.heap_bytes()
            + self.humidity.heap_bytes()
            + self.moisture.heap_bytes()
    }
}
