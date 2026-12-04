//! The climate model of tiers 1 to 3 on the CPU.
//!
//! The surface of each cell has its own temperature: the ground of a land
//! cell, the mixed layer of a sea cell, and the surface of its floes. A
//! free atmosphere on a coarser grid gives the air. Each step takes the block
//! means of the surface up to the atmosphere, brings its time means down to
//! the cells, and steps the surface of each cell in its own temperature.

use isotherm_fields::{Means, Output};
use isotherm_world::{Atmosphere, World};

use crate::atmos::{Atmosphere as Air, BANDS, CP, TILES, default_core};
use crate::circulation::{Circulation, east_north};
use crate::coupling::{CellAir, Downscale, SurfaceBlocks, cell_tiles, reduce};
use crate::grid::{Grid, Vector, dot};
use crate::ledger::Ledger;
use crate::ocean::{Ocean, Water};
use crate::preview::{PREVIEW_TAG, PreviewModel};
use crate::progress::{RunEnd, YearSummary};
use crate::setup::{Setup, State};
pub use crate::setup::{cell_heights, land_cells};
use crate::sun::insolation;
use crate::water::{self, DAY_S, WaterState};
use crate::{STEPS_PER_MONTH, STEPS_PER_YEAR};

/// The Stefan–Boltzmann constant, in W/(m² K⁴).
pub const SIGMA: f64 = 5.670_374e-8;

/// The version of the state of a run. A saved run of another version does
/// not open.
pub const MODEL_VERSION: u32 = 10;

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
    /// The speed of the drift of the sea ice over the speed of the wind of
    /// the lowest level of the core.
    pub ice_drift_factor: f64,
    /// The angle between the drift of the sea ice and the wind, in degrees,
    /// to the right in the north and to the left in the south.
    pub ice_drift_angle_deg: f64,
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
    /// The drop of the albedo of bare sea ice and of the snow on it at the
    /// melting point, in the visible band and in the infrared band. The drop
    /// grows linearly over the last kelvin below the melting point.
    pub albedo_melt_ice: [f64; 2],
    pub albedo_melt_snow: [f64; 2],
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
    /// The depth of the deep layer of the ocean that carries the return
    /// flow of the Ekman transport, in m: the upper end of the range of 150 to
    /// 350 m of Codron (2012, Sect. 2.3).
    pub ocean_deep_m: f64,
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
    /// The roughness length, in m, of bare ground, of a forest, of snow, of
    /// the sea (Frierson et al. 2006), and of sea ice.
    pub roughness_bare_m: f64,
    pub roughness_forest_m: f64,
    pub roughness_snow_m: f64,
    pub roughness_sea_m: f64,
    pub roughness_ice_m: f64,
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
            ice_drift_factor: 0.008,
            ice_drift_angle_deg: 18.0,
            snow_density: 330.0,
            snow_conductivity: 0.31,
            snow_cover_m: 0.02,
            albedo_sea: [0.06, 0.06],
            albedo_land: [0.10, 0.30],
            albedo_snow: [0.96, 0.68],
            albedo_ice: [0.73, 0.33],
            albedo_melt_ice: [0.075, 0.075],
            albedo_melt_snow: [0.10, 0.15],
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
            ocean_diffusivity: 2.6e3,
            ocean_deep_m: 350.0,
            eddy_exponent: 2.6,
            reference_gradient: 6.3e-6,
            current_heat: 1.0,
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
            roughness_bare_m: 0.02,
            roughness_forest_m: 1.0,
            roughness_snow_m: 1e-3,
            roughness_sea_m: 3.21e-5,
            roughness_ice_m: 1e-3,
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

    /// The albedo of the floes in each band, with the share `snow` of the
    /// floes under snow and the surface temperature `t_s` of the floes.
    pub fn floe_albedo(&self, snow: f64, t_s: f64) -> [f64; 2] {
        let melt = (t_s - (self.melting_k - 1.0)).clamp(0.0, 1.0);
        std::array::from_fn(|b| {
            let ice = self.albedo_ice[b] - melt * self.albedo_melt_ice[b];
            let cover = self.albedo_snow[b] - melt * self.albedo_melt_snow[b];
            ice * (1.0 - snow) + cover * snow
        })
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
/// Bolton (1980): `q_s = ε e_s / (p − (1 − ε) e_s)`, with `ε = 0.622`. Where
/// `e_s` reaches `p` or `q_s` reaches 1, the humidity is 1 and its slope 0.
pub fn saturation(t: f64, pressure_pa: f64) -> (f64, f64) {
    const EPSILON: f64 = 0.622;
    let t = t.max(100.0);
    let es = 611.2 * (17.67 * (t - 273.15) / (t - 29.65)).exp();
    let room = pressure_pa - (1.0 - EPSILON) * es;
    if es >= pressure_pa || room <= 0.0 {
        return (1.0, 0.0);
    }
    let q = EPSILON * es / room;
    if q >= 1.0 {
        return (1.0, 0.0);
    }
    let dln = 17.67 * 243.5 / ((t - 29.65) * (t - 29.65));
    (q, q * dln * pressure_pa / room)
}

/// The slope of the capped humidity of tier 1, `min(0.622 e_s / p, 1) d ln e_s / dT`,
/// that the transport of heat of the energy balance uses where `saturation`
/// has capped `q_s`.
pub fn saturation_slope_past_cap(t: f64, pressure_pa: f64) -> f64 {
    let t = t.max(100.0);
    let es = 611.2 * (17.67 * (t - 273.15) / (t - 29.65)).exp();
    let q = (0.622 * es / pressure_pa).min(1.0);
    q * 17.67 * 243.5 / ((t - 29.65) * (t - 29.65))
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
    /// The temperature of the deep layer of the ocean of each cell, in K.
    /// Empty: the deep layer starts at the temperature at sea level.
    pub deep_k: Vec<f64>,
    /// The snow of each band of height of each land cell, and the snow on
    /// the floes of each sea cell in its first band, in kg/m².
    pub snow_kg: Vec<f64>,
    pub means: Means,
    /// The streamfunction of the currents of the sea, in m³/s, as the last
    /// month that ended solved it.
    pub streamfunction: Vec<f64>,
    /// The state of the atmosphere, then the carry of the coupling and the
    /// stress of the currents (see [`air_state_len`]). Empty in an older
    /// world file.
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
            deep_k: state.deep.clone(),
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
            && (self.deep_k.is_empty() || self.deep_k.len() == cells)
            && self.snow_kg.len() == cells * SNOW_BANDS
            && (self.streamfunction.is_empty()
                || self.streamfunction.len()
                    == crate::grid::FACES * crate::gyre::face_size(n).pow(2))
            && self.means.outputs() == Output::ALL
            && self.means.fields().iter().all(|f| f.face_size == n);
        if !fits {
            return Err("The saved run does not match its grid.".to_owned());
        }
        let deep = if self.deep_k.is_empty() {
            self.temperature_k.clone()
        } else {
            self.deep_k
        };
        let state = State {
            temperature: self.temperature_k,
            ground: self.ground_k,
            ice: self.ice_m,
            ice_fraction: self.ice_fraction,
            deep,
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
            + self.deep_k.capacity()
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

/// The V-cycles of the diffusion of the humidity in each step of the GPU
/// engine, which still runs the model of tier 1 and 2 with a 2D humidity.
pub const HUMIDITY_CYCLES: usize = 3;

/// The f64 buffers of a model for each cell, other than the ones of the
/// ocean and the circulation: the terrain, the state, the water, the
/// coupling, and the outputs.
pub const F64_PER_CELL: usize = 63 + 3 * SNOW_BANDS;

/// The values that the run saves after the state of the atmosphere: the
/// carry of each core cell, and the stress of the month and of the last month
/// of each model cell.
pub fn air_state_len(n: usize) -> usize {
    let core = 6 * default_core(n).pow(2);
    Air::state_len(n) + 2 * core + 6 * n * n * 6 + 1
}

/// The heap bytes of the coupling at face size `n`: the blocks of the core
/// cells and the tables of the spline.
pub fn coupling_bytes(n: usize) -> u64 {
    let c = default_core(n);
    SurfaceBlocks::bytes(6 * c * c) + Downscale::bytes(n, c)
}

/// The energy and the water that a run holds, and what crossed its
/// boundary. A model step changes each total by the flow of the step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Budget {
    /// The energy of the air, of the surface, and of the carry, in J. The
    /// surface holds `C T`, the latent heat of the ice and the snow as
    /// `−L_f m`.
    pub energy: f64,
    /// The light that the planet absorbed minus the infrared that it sent to
    /// space, plus the energy of the snow that left, summed over the steps,
    /// in J.
    pub energy_in: f64,
    /// The change of the energy by the transport of the heat of the ocean,
    /// summed over the steps, in J.
    pub energy_transport: f64,
    /// The water of the air, the soil, the snow, and the carry, in kg.
    pub water: f64,
    /// The water that left the soil, the snow, and the air to the sea and to
    /// the rivers, minus the water that the sea gave to the air, summed over
    /// the steps, in kg.
    pub water_out: f64,
    /// The sum of the light that the planet absorbed and the infrared that
    /// it sent to space, and the sum of the rain, over the steps, as the
    /// scales of the two flows, in J and in kg.
    pub energy_gross: f64,
    pub water_gross: f64,
}

/// The parts of a run that a start or a restore makes.
struct Parts {
    state: State,
    moisture: WaterState,
    ledger: Ledger,
    circulation: Circulation,
    air: Air,
    /// True if the air starts from a spin-up.
    spin_up_air: bool,
    /// The carry and the stress of a restored run.
    saved: Option<Saved>,
}

/// What a run saves besides the atmosphere.
struct Saved {
    carry_e: Vec<f64>,
    carry_w: Vec<f64>,
    stress_sum: Vec<Vector>,
    stress_count: u32,
}

/// A run of the model on one world, on the CPU.
pub struct CoreModel {
    setup: Setup,
    state: State,
    ledger: Ledger,
    grid: Grid,
    ocean: Ocean,
    drift: crate::ice_drift::Drift,
    /// The heat of the open water that drifting ice reached, in W/m².
    ice_heat: Vec<f64>,
    circulation: Circulation,
    air: Air,
    blocks: SurfaceBlocks,
    downscale: Downscale,
    cell_air: CellAir,
    /// The water of each cell.
    moisture: WaterState,
    /// The precipitation, the snowfall, the runoff, and the evaporation of
    /// each cell, in kg/(m² s) in a step and in mm/day after it, and its
    /// cloud cover.
    precip: Vec<f64>,
    snowfall: Vec<f64>,
    runoff: Vec<f64>,
    evaporation: Vec<f64>,
    /// The flux into the air of each cell, with the heat of the snowfall,
    /// in W/m².
    air_flux: Vec<f64>,
    cloud: Vec<f64>,
    water: Vec<Water>,
    /// The temperature 2 m above the surface of each cell, in K.
    t2m: Vec<f64>,
    /// The sum of the stress of the sea over the steps of the month, and the
    /// steps in it.
    stress_sum: Vec<Vector>,
    stress_count: u32,
    sun: Vec<f64>,
    lap: Vec<f64>,
    rhs: Vec<f64>,
    out_t: Vec<f64>,
    out_ice: Vec<f64>,
    out_q: Vec<f64>,
    out_veg: Vec<f64>,
    /// The outputs of the circulation: the pressure, the wind and the
    /// current east and north, and the temperature of the sea.
    out_circulation: [Vec<f64>; 6],
    flow: Budget,
    mean_olr: f64,
}

/// The fluxes of a surface at `ts` with the exchange `c` in kg/(m² s) and the
/// wetness `beta`, for the latent heat `lv`: the sensible heat and the
/// latent heat that it gives to the air, the evaporation, and the
/// derivatives of the three by `ts`.
fn turbulence(lv: f64, ts: f64, c: f64, beta: f64, a: &Skin) -> [f64; 6] {
    let (qs, dqs) = saturation(ts, a.ps);
    let e = c * beta * (qs - a.qa);
    let de = c * beta * dqs;
    [c * CP * (ts - a.t_ref), lv * e, e, c * CP, lv * de, de]
}

/// The values that the surface step of a cell takes from the air.
#[derive(Clone, Copy)]
struct Skin {
    /// The temperature with the dry static energy of the lowest level at the
    /// ground, in K.
    t_ref: f64,
    qa: f64,
    lw_dn: f64,
    ps: f64,
}

impl CoreModel {
    /// A run that starts at the local radiative balance of each cell.
    pub fn new(world: &World, face_size: usize) -> CoreModel {
        CoreModel::with_params(world, face_size, Params::earth())
    }

    pub fn with_params(world: &World, face_size: usize, params: Params) -> CoreModel {
        CoreModel::with_core(world, face_size, params, default_core(face_size))
    }

    /// A run with the atmosphere on the core grid of `core_n` cells along a
    /// face, which divides `face_size`.
    pub fn with_core(world: &World, face_size: usize, params: Params, core_n: usize) -> CoreModel {
        CoreModel::start(world, face_size, params, core_n, true)
    }

    /// A run with no spin-up of the air: the air starts at rest. For the
    /// measure of the speed of a device, not for a run.
    pub fn unspun(world: &World, face_size: usize, core_n: usize) -> CoreModel {
        let mut model = CoreModel::start(world, face_size, Params::earth(), core_n, false);
        model.reduce_surface(model.ledger.step);
        model.air.rest_columns(&model.setup, &model.blocks, 0.0);
        model
    }

    fn start(
        world: &World,
        face_size: usize,
        params: Params,
        core_n: usize,
        spin_up_air: bool,
    ) -> CoreModel {
        let grid = Grid::new(face_size);
        let setup = Setup::new(world, &grid, params);
        let state = setup.initial_state(&grid);
        let moisture = setup.initial_water(&state);
        let circulation = Circulation::new(&grid, &setup, &state.temperature);
        let air = Air::with_core(&grid, &setup, core_n);
        let parts = Parts {
            state,
            moisture,
            ledger: Ledger::new(face_size),
            circulation,
            air,
            spin_up_air,
            saved: None,
        };
        CoreModel::build(grid, setup, parts)
    }

    fn build(grid: Grid, setup: Setup, parts: Parts) -> CoreModel {
        let Parts {
            state,
            moisture,
            ledger,
            circulation,
            air,
            spin_up_air,
            saved,
        } = parts;
        let n = grid.len();
        let zeros = || vec![0.0; n];
        let core_cells = air.core_grid().len();
        let downscale = Downscale::new(&grid, air.core_grid(), &setup);
        let t2m = (0..n).map(|i| setup.surface_air_k(&state, i)).collect();
        let mut model = CoreModel {
            circulation,
            blocks: SurfaceBlocks::new(core_cells),
            downscale,
            cell_air: CellAir::new(n),
            air,
            moisture,
            precip: zeros(),
            snowfall: zeros(),
            runoff: zeros(),
            evaporation: zeros(),
            air_flux: zeros(),
            cloud: zeros(),
            t2m,
            stress_sum: vec![[0.0; 3]; n],
            stress_count: 0,
            out_circulation: std::array::from_fn(|_| zeros()),
            ocean: Ocean::new(&grid),
            drift: Default::default(),
            ice_heat: zeros(),
            water: vec![Water::Land; n],
            sun: zeros(),
            lap: zeros(),
            rhs: zeros(),
            out_t: zeros(),
            out_ice: zeros(),
            out_q: zeros(),
            out_veg: zeros(),
            flow: Budget::default(),
            mean_olr: 0.0,
            setup,
            state,
            ledger,
            grid,
        };
        if let Some(s) = saved {
            model.blocks.carry_e.copy_from_slice(&s.carry_e);
            model.blocks.carry_w.copy_from_slice(&s.carry_w);
            model.stress_sum = s.stress_sum;
            model.stress_count = s.stress_count;
        }
        if spin_up_air {
            model.spin_up_air();
        }
        model
    }

    /// Takes the block means of the surface at the step `step` up to the
    /// atmosphere.
    fn reduce_surface(&mut self, step: u64) {
        let dt = self.setup.dt;
        insolation(
            &self.setup.sky,
            &self.grid,
            step as f64 * dt,
            dt,
            &mut self.sun,
        );
        reduce(
            &self.grid,
            self.air.core_grid(),
            self.downscale.block(),
            &self.setup,
            &self.state,
            &self.moisture,
            &self.sun,
            &mut self.blocks,
        );
    }

    /// Spins up the air from the state of the run.
    fn spin_up_air(&mut self) {
        self.reduce_surface(self.ledger.step);
        self.air.spin_up(&self.setup, &self.blocks);
    }

    /// Diffuses the heat of the mixed layer between the sea cells and
    /// carries it with the currents. The heat that reaches a cell under ice
    /// melts the ice from below.
    fn transport_ocean_heat(&mut self) {
        let before = self.surface_totals().0;
        let s = &self.setup;
        let p = &s.params;
        let st = &mut self.state;
        let n = self.grid.len();
        let capacity = p.ocean_capacity;
        let latent = p.ice_density * p.fusion;
        let drift = crate::ice_drift::DriftParams {
            factor: p.ice_drift_factor,
            angle: p.ice_drift_angle_deg.to_radians(),
            max_fraction: p.max_ice_fraction,
            radius_m: s.radius_m,
        };
        self.drift.step(
            &self.grid,
            &s.land,
            &self.cell_air.wind,
            &drift,
            s.dt,
            &mut st.ice,
            &mut st.ice_fraction,
            &mut st.snow,
            SNOW_BANDS,
            &mut st.ground,
        );
        // The ice that drifts into open water takes the heat of the water
        // above the freezing point. If that heat melts the ice and its snow,
        // they melt at once and the water stays open. Otherwise the heat
        // melts the ice from below with the heat of the transport.
        let mut water_out = 0.0;
        for i in 0..n {
            self.ice_heat[i] = 0.0;
            if !s.land[i] && st.ice[i] > 0.0 && st.temperature[i] > p.freezing_k {
                let mass = st.ice_fraction[i] * st.snow[i * SNOW_BANDS];
                if let Some(t) = crate::ice_drift::melt_at_once(
                    st.temperature[i],
                    st.ice[i],
                    mass,
                    p.freezing_k,
                    capacity,
                    latent,
                    p.fusion,
                ) {
                    st.ice[i] = 0.0;
                    st.ice_fraction[i] = 0.0;
                    st.snow[i * SNOW_BANDS] = 0.0;
                    water_out += self.grid.area(i) * mass;
                    st.temperature[i] = t;
                } else {
                    self.ice_heat[i] = capacity * (st.temperature[i] - p.freezing_k) / s.dt;
                    st.temperature[i] = p.freezing_k;
                }
            }
        }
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
        self.circulation.advect(
            &self.grid,
            &self.water,
            p.freezing_k,
            capacity,
            s.dt,
            &mut st.temperature,
            &mut st.deep,
            &mut self.rhs,
        );
        for i in 0..n {
            if self.water[i] != Water::Frozen {
                continue;
            }
            let melt = s.dt * (self.rhs[i] + self.ice_heat[i]) / latent;
            let ice = st.ice[i];
            let a = st.ice_fraction[i];
            // The snow of the floes has the mass `a S`, which a change of the
            // cover keeps.
            let mass = a * st.snow[i * SNOW_BANDS];
            if melt >= ice {
                // The snow melts in the sea with the heat that the ice did
                // not take.
                st.ice[i] = 0.0;
                st.ice_fraction[i] = 0.0;
                st.snow[i * SNOW_BANDS] = 0.0;
                water_out += self.grid.area(i) * mass;
                st.temperature[i] =
                    p.freezing_k + ((melt - ice) * latent - mass * p.fusion) / capacity;
            } else {
                let a1 = (a - a / (2.0 * ice) * melt).max(1e-3);
                st.ice_fraction[i] = a1;
                st.ice[i] = ice - melt;
                st.snow[i * SNOW_BANDS] = mass / a1;
            }
        }
        self.flow.water_out += water_out * s.radius_m.powi(2);
        self.flow.energy_transport += s.radius_m.powi(2) * (self.surface_totals().0 - before);
    }

    /// Advances the run by one step.
    #[allow(clippy::needless_range_loop)]
    pub fn step(&mut self) {
        self.step_air();
        let (absorbed, outgoing) = self.step_surface();
        self.finish_step(absorbed, outgoing);
    }

    /// The first half of a step: the insolation, the blocks, the atmosphere,
    /// and the air of each cell. A test of the surface step calls it and
    /// then `step_surface`.
    pub fn step_air(&mut self) {
        let dt = self.setup.dt;
        self.reduce_surface(self.ledger.step);
        self.air.step(&self.setup, &self.blocks, dt);
        let means = self.air.means();
        self.downscale.apply(
            &self.grid,
            &self.setup,
            &self.blocks,
            means,
            &mut self.cell_air,
        );
    }

    /// The second half of a step: the surface of each cell with the air of
    /// `step_air`, and the carry. Returns the light that the planet absorbs
    /// and the infrared that it emits, in W/m². The outputs of the step
    /// follow in `finish_step`.
    pub fn step_surface(&mut self) -> (f64, f64) {
        let n = self.grid.len();
        let dt = self.setup.dt;
        let means = self.air.means();
        let core_cells = self.blocks.cells();
        let block = self.downscale.block();
        let sphere = 4.0 * std::f64::consts::PI;
        // The light of each block: the surface of the cells absorbs what the
        // core says that the surface of the block absorbs.
        let mut model_sw = vec![0.0; core_cells];
        let mut block_area = vec![0.0; core_cells];
        {
            let (s, st, mo) = (&self.setup, &self.state, &self.moisture);
            for i in 0..n {
                let c = block[i] as usize;
                let tiles = cell_tiles(s, st, mo, i);
                let ca = &self.cell_air;
                let mut absorbed = 0.0;
                for tile in tiles.iter().filter(|t| t.share > 0.0) {
                    for b in 0..BANDS {
                        let (a, r) = (tile.albedo[b], ca.r_up[i][b]);
                        absorbed += tile.share * ca.sw_dn[i][b] * (1.0 - a) / (1.0 - a * r);
                    }
                }
                model_sw[c] += self.grid.area(i) * absorbed;
                block_area[c] += self.grid.area(i);
            }
        }
        let sw_scale: Vec<f64> = (0..core_cells)
            .map(|c| {
                let insol =
                    self.blocks.insolation[c * BANDS] + self.blocks.insolation[c * BANDS + 1];
                let target = block_area[c] * (insol - means.sw_reflected[c] - means.sw_air[c]);
                if model_sw[c] > 1e-9 * block_area[c] {
                    target / model_sw[c]
                } else {
                    1.0
                }
            })
            .collect();
        // What the core gave the air and took from the soil, per block.
        let mut core_flux = vec![0.0; core_cells];
        let mut core_evap = vec![0.0; core_cells];
        for c in 0..core_cells {
            let (mut f, mut e) = (-means.lw_mismatch[c], 0.0);
            for t in 0..TILES {
                let j = c * TILES + t;
                let share = self.blocks.share[j];
                f += share * (means.sensible[j] + means.latent[j] - means.lw_net[j]);
                e += share * means.evaporation[j];
            }
            core_flux[c] = f;
            core_evap[c] = e;
        }
        let mut model_flux = vec![0.0; core_cells];
        let mut model_evap = vec![0.0; core_cells];

        let s = &self.setup;
        let st = &mut self.state;
        let mo = &mut self.moisture;
        let p = s.params.clone();
        let latent = p.ice_density * p.fusion;
        let lv = p.lv;
        let ca = &self.cell_air;
        let (mut water_out, mut energy_export, mut rain) = (0.0, 0.0, 0.0);
        for i in 0..n {
            let c = block[i] as usize;
            let area = self.grid.area(i);
            let scale = sw_scale[c];
            let air = Skin {
                t_ref: ca.t_ref[i],
                qa: ca.qa[i],
                lw_dn: ca.lw_dn[i],
                ps: ca.ps[i],
            };
            let tiles = cell_tiles(s, st, mo, i);
            let absorb = |t: usize| -> f64 {
                (0..BANDS)
                    .map(|b| {
                        let (a, r) = (tiles[t].albedo[b], ca.r_up[i][b]);
                        scale * ca.sw_dn[i][b] * (1.0 - a) / (1.0 - a * r)
                    })
                    .sum()
            };
            let precip = ca.precip[i];
            self.precip[i] = precip;
            rain += area * dt * precip;
            // The flux into the air, the evaporation, and the snowfall of
            // the cell, per m² of the cell.
            let (flux, evap, snowfall, t2, q2);
            // The humidity 2 m above a tile with the evaporation `e`, on the
            // log profile of the lowest level, as the temperature.
            let humidity_2m = |e: f64, t: usize| -> f64 {
                let c = ca.exchange[i][t];
                let excess = if c > 0.0 {
                    (1.0 - ca.weight_2m[i][t]) * e / c
                } else {
                    0.0
                };
                (ca.qa[i] + excess).max(0.0)
            };
            if s.land[i] {
                let tile = &tiles[0];
                let sw = absorb(0);
                let tg = st.ground[i];
                let heat = p.land_capacity / dt;
                let balance = |tg: f64, e_fixed: Option<f64>| -> (f64, [f64; 6]) {
                    let f = turbulence(lv, tg, ca.exchange[i][0], tile.wetness, &air);
                    let net = sw + air.lw_dn - SIGMA * tg.powi(4) - f[0] - f[1];
                    let (net, de) = match e_fixed {
                        Some(e) => (net + f[1] - lv * e, 0.0),
                        None => (net, f[4]),
                    };
                    let den = heat + 4.0 * SIGMA * tg.powi(3) + f[3] + de;
                    (net / den, f)
                };
                let (dtemp, _) = balance(tg, None);
                let tg1 = tg + dtemp;
                let t2m = tg1 + ca.weight_2m[i][0] * (air.t_ref - tg1);
                // The snow of each band of height.
                let (mut melted, mut spill, mut fall) = (0.0, 0.0, 0.0);
                let bands = s.band_shares(i);
                let mut snow_new = [0.0; SNOW_BANDS];
                for k in 0..SNOW_BANDS {
                    let band =
                        s.band_temperature(ca.ta[i], t2m, s.band_height_m[i][k] - s.height_m[i]);
                    let snow = st.snow[i * SNOW_BANDS + k];
                    let share = p.snow_share(band) * bands[k];
                    let fresh = snow + dt * precip * share;
                    let melt = (dt * p.degree_day_snow * p.positive_degrees(band)).min(fresh);
                    let left = fresh - melt;
                    spill += (left - p.max_snow_kg).max(0.0) / SNOW_BANDS as f64;
                    snow_new[k] = left.min(p.max_snow_kg);
                    melted += melt / SNOW_BANDS as f64;
                    fall += precip * share / SNOW_BANDS as f64;
                }
                snowfall = fall;
                let soil = mo.soil[i];
                let inflow = dt * (precip - fall) + melted;
                let avail = soil + inflow;
                let mut f = turbulence(lv, tg, ca.exchange[i][0], tile.wetness, &air);
                let mut e = f[2] + f[5] * dtemp;
                let mut dtemp = dtemp;
                if dt * e > avail {
                    // The soil gives at most the water that it has.
                    e = (avail / dt).max(0.0);
                    (dtemp, f) = balance(tg, Some(e));
                }
                let tg2 = tg + dtemp;
                let h1 = f[0] + f[3] * dtemp;
                let lw_up = SIGMA * tg.powi(4) + 4.0 * SIGMA * tg.powi(3) * dtemp;
                flux = h1 + lv * e + lw_up - air.lw_dn;
                evap = e;
                st.ground[i] = tg2 - melted * p.fusion / p.land_capacity;
                for k in 0..SNOW_BANDS {
                    st.snow[i * SNOW_BANDS + k] = snow_new[k];
                }
                let (w, runoff) = water::bucket(&p, soil, inflow, dt * e);
                mo.soil[i] = w;
                // The spill is the snow over the cap of the step, in kg/m².
                self.runoff[i] = (runoff + spill) / dt;
                water_out += area * (runoff + spill);
                energy_export += area * spill * p.fusion;
                // The leaves follow the soil water and the temperature, and
                // the canopy follows the leaves.
                let beta = water::wetness(&p, w);
                let target = water::target_lai(&p, t2m, beta);
                mo.lai[i] = water::relax(mo.lai[i], target, dt, p.lai_time_s);
                mo.canopy[i] = water::relax(mo.canopy[i], mo.lai[i], dt, p.canopy_time_s);
                st.temperature[i] = ca.ta[i] + s.lapse * s.height_m[i];
                let ground = st.ground[i];
                t2 = ground + ca.weight_2m[i][0] * (air.t_ref - ground);
                q2 = humidity_2m(e, 0);
            } else if st.ice[i] <= 0.0 {
                let tile = &tiles[1];
                let sw = absorb(1);
                let t = st.temperature[i];
                let f = turbulence(lv, t, ca.exchange[i][1], tile.wetness, &air);
                let net = sw + air.lw_dn - SIGMA * t.powi(4) - f[0] - f[1];
                let den = p.ocean_capacity / dt + 4.0 * SIGMA * t.powi(3) + f[3] + f[4];
                let dtemp = net / den;
                let e = f[2] + f[5] * dtemp;
                flux = f[0]
                    + f[3] * dtemp
                    + lv * e
                    + SIGMA * t.powi(4)
                    + 4.0 * SIGMA * t.powi(3) * dtemp
                    - air.lw_dn;
                evap = e;
                snowfall = 0.0;
                let mut t1 = t + dtemp;
                water_out += area * dt * (precip - e);
                t2 = t1 + ca.weight_2m[i][1] * (air.t_ref - t1);
                q2 = humidity_2m(e, 1);
                if t1 < p.freezing_k {
                    let ice = p.ocean_capacity * (p.freezing_k - t1) / latent;
                    st.ice[i] = ice;
                    st.ice_fraction[i] = (ice / p.new_ice_m).min(p.max_ice_fraction);
                    t1 = p.freezing_k;
                    st.ground[i] = t1;
                }
                st.temperature[i] = t1;
                self.runoff[i] = 0.0;
            } else {
                // A cell with floes and open water between them.
                let a = st.ice_fraction[i];
                let ice = st.ice[i];
                let snow0 = st.snow[i * SNOW_BANDS];
                let (floe, lead) = (&tiles[2], &tiles[1]);
                let k = floe.conductance;
                let ts = floe.t_s;
                let light = absorb(2);
                let ex = ca.exchange[i][2];
                let f = turbulence(lv, ts, ex, floe.wetness, &air);
                let net =
                    light + k * (p.freezing_k - ts) + air.lw_dn - SIGMA * ts.powi(4) - f[0] - f[1];
                let den = k + 4.0 * SIGMA * ts.powi(3) + f[3] + f[4];
                let (mut ts1, mut melt_mass) = (ts + net / den, 0.0);
                let (fl, e_f);
                let at_melting = |ts1: f64| {
                    let m = turbulence(lv, ts1, ex, floe.wetness, &air);
                    let surplus = light + k * (p.freezing_k - ts1) + air.lw_dn
                        - SIGMA * ts1.powi(4)
                        - m[0]
                        - m[1];
                    (m, surplus)
                };
                // The linear step can pass the melting point where the
                // heat at the melting point is a deficit. Then the surface
                // keeps the linear step, so that the heat closes.
                if ts1 >= p.melting_k && at_melting(p.melting_k).1 > 0.0 {
                    // A melting surface stays at the melting point and the
                    // heat that it does not give or conduct melts the snow,
                    // then the ice.
                    ts1 = p.melting_k;
                    let (m, surplus) = at_melting(ts1);
                    melt_mass = dt * surplus / p.fusion;
                    fl = m[0] + m[1] + SIGMA * ts1.powi(4) - air.lw_dn;
                    e_f = m[2];
                } else {
                    let dtemp = ts1 - ts;
                    e_f = f[2] + f[5] * dtemp;
                    fl = f[0]
                        + f[3] * dtemp
                        + lv * e_f
                        + SIGMA * ts.powi(4)
                        + 4.0 * SIGMA * ts.powi(3) * dtemp
                        - air.lw_dn;
                }
                // The open water between the floes at the freezing point.
                let tf = p.freezing_k;
                let sw_lead = absorb(1);
                let fe = turbulence(lv, tf, ca.exchange[i][1], lead.wetness, &air);
                let fl_lead = fe[0] + fe[1] + SIGMA * tf.powi(4) - air.lw_dn;
                let e_lead = fe[2];
                flux = a * fl + (1.0 - a) * fl_lead;
                evap = a * e_f + (1.0 - a) * e_lead;
                // The snow on the floes: the mass of the cell is `a S`.
                let air2 = ts1 + ca.weight_2m[i][2] * (air.t_ref - ts1);
                t2 = a * air2 + (1.0 - a) * (tf + ca.weight_2m[i][1] * (air.t_ref - tf));
                q2 = a * humidity_2m(e_f, 2) + (1.0 - a) * humidity_2m(e_lead, 1);
                let fall = precip * a * p.snow_share(air2);
                snowfall = fall;
                let snow_melt = melt_mass.min(snow0);
                let mass = a * snow0 + dt * fall - a * snow_melt;
                let top = a * (melt_mass - snow_melt) / p.ice_density;
                let mut grow = dt * a * k * (p.freezing_k - ts1) / latent - top;
                let lead_grow = dt * (1.0 - a) * (fl_lead - sw_lead) / latent;
                grow += lead_grow;
                let mut a1 = a;
                if lead_grow > 0.0 {
                    a1 += lead_grow / p.new_ice_m;
                }
                if grow < 0.0 {
                    a1 += a / (2.0 * ice) * grow;
                }
                let mut ice1 = ice + grow;
                water_out += area * (dt * (precip - fall) - dt * evap + a * snow_melt);
                let mut t_ocean = p.freezing_k;
                if ice1 <= 0.0 {
                    // The ice is gone. The snow melts in the sea, and the
                    // heat that the ice did not take warms the sea.
                    let left = -ice1 * latent - mass * p.fusion;
                    water_out += area * mass;
                    ice1 = 0.0;
                    a1 = 0.0;
                    t_ocean = p.freezing_k + left / p.ocean_capacity;
                    st.snow[i * SNOW_BANDS] = 0.0;
                    if t_ocean < p.freezing_k {
                        ice1 = p.ocean_capacity * (p.freezing_k - t_ocean) / latent;
                        a1 = (ice1 / p.new_ice_m).min(p.max_ice_fraction);
                        t_ocean = p.freezing_k;
                    }
                } else {
                    a1 = a1.clamp((ice1 / p.new_ice_m).min(1e-3), p.max_ice_fraction);
                    a1 = a1.max(1e-3);
                    let mut s1 = mass / a1;
                    if s1 > p.max_snow_kg {
                        // The snow above the most that a floe keeps melts in
                        // the sea and freezes as ice.
                        let spill = (s1 - p.max_snow_kg) * a1;
                        s1 = p.max_snow_kg;
                        water_out += area * spill;
                        ice1 += spill * p.fusion / latent;
                    }
                    st.snow[i * SNOW_BANDS] = s1;
                }
                st.ice[i] = ice1;
                st.ice_fraction[i] = a1;
                st.ground[i] = if ice1 > 0.0 { ts1 } else { p.freezing_k };
                st.temperature[i] = t_ocean;
                self.runoff[i] = 0.0;
            }
            self.t2m[i] = t2;
            mo.humidity[i] = q2;
            self.snowfall[i] = snowfall;
            self.evaporation[i] = evap;
            self.air_flux[i] = flux + p.fusion * snowfall;
            model_flux[c] += area * (flux + p.fusion * snowfall);
            model_evap[c] += area * evap;
        }
        // The carry: what the cells gave the air and took from the soil
        // that the core did not.
        for c in 0..core_cells {
            self.blocks.carry_e[c] =
                dt * (model_flux[c] - block_area[c] * core_flux[c]) / block_area[c];
            self.blocks.carry_w[c] =
                dt * (model_evap[c] - block_area[c] * core_evap[c]) / block_area[c];
        }
        let (mut absorbed, mut outgoing) = (0.0, 0.0);
        let core = self.air.core_grid();
        for c in 0..core_cells {
            let insol = self.blocks.insolation[c * BANDS] + self.blocks.insolation[c * BANDS + 1];
            absorbed += core.area(c) * (insol - means.sw_reflected[c]);
            outgoing += core.area(c) * means.olr[c];
        }
        self.mean_olr = outgoing / sphere;
        let r2 = self.setup.radius_m.powi(2);
        self.flow.energy_in += r2 * (dt * (absorbed - outgoing) + energy_export);
        self.flow.water_out += r2 * water_out;
        self.flow.energy_gross += r2 * dt * (absorbed + outgoing);
        self.flow.water_gross += r2 * rain;
        (absorbed, outgoing)
    }

    /// The temperature 2 m above the surface of each cell in the last
    /// surface step, in K.
    pub fn air_2m_k(&self) -> &[f64] {
        &self.t2m
    }

    /// The monthly means, the currents at the end of a month, and the
    /// bookkeeping of a step.
    fn finish_step(&mut self, absorbed: f64, outgoing: f64) {
        let n = self.grid.len();
        self.transport_ocean_heat();
        let s = &self.setup;
        let p = &s.params;
        let ca = &self.cell_air;
        for i in 0..n {
            self.out_t[i] = self.t2m[i] - 273.15;
            self.out_ice[i] = s.cover(&self.state, i);
            self.cloud[i] = ca.cloud[i];
            self.out_q[i] = self.moisture.humidity[i] * 1000.0;
            let st = self.stress_sum[i];
            let v = ca.stress[i];
            self.stress_sum[i] = [st[0] + v[0], st[1] + v[1], st[2] + v[2]];
        }
        self.stress_count += 1;
        let [out_p, wind_e, wind_n, current_e, current_n, sst] = &mut self.out_circulation;
        let current = self.circulation.current();
        for i in 0..n {
            let (east, north) = east_north(self.grid.center(i));
            out_p[i] = ca.slp[i] / 100.0;
            wind_e[i] = dot(ca.wind[i], east);
            wind_n[i] = dot(ca.wind[i], north);
            current_e[i] = dot(current[i], east);
            current_n[i] = dot(current[i], north);
            sst[i] = if s.land[i] {
                0.0
            } else if self.state.ice[i] > 0.0 {
                p.freezing_k - 273.15
            } else {
                self.state.temperature[i] - 273.15
            };
            self.out_veg[i] = if s.land[i] {
                water::vegetation_cover(p, self.moisture.lai[i])
            } else {
                0.0
            };
            self.precip[i] *= DAY_S;
            self.snowfall[i] *= DAY_S;
            self.runoff[i] *= DAY_S;
        }
        let mo = &self.moisture;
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
                &self.out_q,
                &self.cloud,
                &self.precip,
                &self.snowfall,
                &mo.soil,
                &self.out_veg,
                &self.runoff,
            ],
        );
        if (self.ledger.step + 1).is_multiple_of(u64::from(STEPS_PER_MONTH)) {
            let k = f64::from(self.stress_count);
            let mean: Vec<Vector> = self
                .stress_sum
                .iter()
                .map(|v| [v[0] / k, v[1] / k, v[2] / k])
                .collect();
            self.circulation
                .month_end_from_stress(&self.grid, s, &self.ledger.means, &mean);
            self.stress_sum.fill([0.0; 3]);
            self.stress_count = 0;
        }
        self.ledger.add_energy(absorbed, outgoing);
        let (state, moisture, air) = (&self.state, &self.moisture, &self.air);
        let finite = ca.ta.iter().all(|t| t.is_finite());
        self.ledger.end_step(self.grid.areas(), || {
            state.is_healthy() && moisture.is_healthy() && air.is_healthy() && finite
        });
    }

    /// The energy and the water that the run holds, and what crossed its
    /// boundary since the model was made.
    pub fn budget(&mut self) -> Budget {
        let r2 = self.setup.radius_m.powi(2);
        let (e_surface, w_surface) = self.surface_totals();
        let core = self.air.core_grid();
        let (mut carry_e, mut carry_w) = (0.0, 0.0);
        for c in 0..core.len() {
            carry_e += core.area(c) * self.blocks.carry_e[c];
            carry_w += core.area(c) * self.blocks.carry_w[c];
        }
        Budget {
            energy: self.air.total_energy() + r2 * (e_surface + carry_e),
            water: self.air.total_water() + r2 * (w_surface + carry_w),
            ..self.flow
        }
    }

    /// The energy and the water of the surface, per m² of the sphere summed
    /// over the cells with the area in steradians.
    fn surface_totals(&self) -> (f64, f64) {
        let p = &self.setup.params;
        let s = &self.setup;
        let st = &self.state;
        let mo = &self.moisture;
        let (mut e_surface, mut w_surface) = (0.0, 0.0);
        for i in 0..self.grid.len() {
            let a = self.grid.area(i);
            if s.land[i] {
                let snow: f64 = st.snow[i * SNOW_BANDS..(i + 1) * SNOW_BANDS]
                    .iter()
                    .sum::<f64>()
                    / SNOW_BANDS as f64;
                e_surface += a * (p.land_capacity * st.ground[i] - p.fusion * snow);
                w_surface += a * (mo.soil[i] + snow);
            } else {
                let snow = st.ice_fraction[i] * st.snow[i * SNOW_BANDS];
                let snow = if st.ice[i] > 0.0 { snow } else { 0.0 };
                e_surface += a
                    * (p.ocean_capacity * st.temperature[i]
                        + self.circulation.deep_capacity() * st.deep[i]
                        - p.ice_density * p.fusion * st.ice[i]
                        - p.fusion * snow);
                w_surface += a * snow;
            }
        }
        (e_surface, w_surface)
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

    /// The atmosphere.
    pub fn atmosphere(&self) -> &Air {
        &self.air
    }

    pub fn atmosphere_mut(&mut self) -> &mut Air {
        &mut self.air
    }

    /// The air of each cell in the last step.
    pub fn cell_air(&self) -> &CellAir {
        &self.cell_air
    }

    /// The surface of each core cell that the last step gave the atmosphere.
    pub fn blocks(&self) -> &SurfaceBlocks {
        &self.blocks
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

    /// The steps of the core in the last model step.
    pub fn core_steps(&self) -> usize {
        self.air.diagnostics().substeps
    }

    /// The most iterations of a solve of the atmosphere in the last step.
    pub fn iterations(&self) -> usize {
        self.air.diagnostics().helmholtz_iterations
    }

    pub fn means(&self) -> &Means {
        &self.ledger.means
    }

    /// The temperature of the surface air of each cell at its sea level, in
    /// K: the mixed layer of a sea cell, and the lowest level of the air
    /// above a land cell.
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

    /// The flux into the air of each cell in the last surface step, with the
    /// heat of the snowfall, in W/m².
    pub fn air_flux(&self) -> &[f64] {
        &self.air_flux
    }

    /// The evaporation of each cell in the last step, in kg/(m² s).
    pub fn evaporation(&self) -> &[f64] {
        &self.evaporation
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

    /// The temperature 2 m above the surface of each cell, in °C.
    pub fn surface_temperature_c(&self, out: &mut [f64]) {
        for (i, out) in out.iter_mut().enumerate() {
            *out = self.t2m[i] - 273.15;
        }
    }

    /// The mean of the outgoing infrared over the planet in the last step,
    /// in W/m².
    pub fn mean_olr(&self) -> f64 {
        self.mean_olr
    }

    /// The mean of a field over the planet, weighted by area.
    pub fn global_mean(&self, values: &[f64]) -> f64 {
        let sum: f64 = (0..self.grid.len())
            .map(|i| values[i] * self.grid.area(i))
            .sum();
        sum / (4.0 * std::f64::consts::PI)
    }

    /// The state of the atmosphere, the carry of the coupling, and the stress
    /// of the currents, as [`air_state_len`] counts them.
    fn air_blob(&self) -> Vec<f64> {
        let mut out = self.air.state();
        out.extend_from_slice(&self.blocks.carry_e);
        out.extend_from_slice(&self.blocks.carry_w);
        out.extend(self.stress_sum.iter().flatten());
        out.extend(self.circulation.stress().iter().flatten());
        out.push(f64::from(self.stress_count));
        out
    }

    pub fn snapshot(&self) -> RunState {
        RunState::from_parts(
            self.grid.n(),
            &self.state,
            &self.ledger,
            self.circulation.streamfunction(),
            &self.air_blob(),
        )
        .with_water(self.moisture.clone())
    }

    /// A run that continues a saved state on `world`.
    pub fn restore(world: &World, state: RunState) -> Result<CoreModel, String> {
        CoreModel::restore_with_core(world, state, None)
    }

    /// The same with the core grid `core_n` (it divides the face size), or
    /// the default core grid if `None`.
    pub fn restore_with_core(
        world: &World,
        state: RunState,
        core_n: Option<usize>,
    ) -> Result<CoreModel, String> {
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
        let mut air = match core_n {
            Some(core_n) => Air::with_core(&grid, &setup, core_n),
            None => Air::new(&grid, &setup),
        };
        let cells = grid.len();
        let core = air.core_grid().len();
        let atmosphere = Air::state_len(n);
        let fits = air_state_len(n) == air_state.len();
        let spin_up_air = !fits || air.set_state(&air_state[..atmosphere]).is_err();
        let vectors = |at: usize| -> Vec<Vector> {
            air_state[at..at + 3 * cells].as_chunks::<3>().0.to_vec()
        };
        let (saved, circulation) = if fits && !spin_up_air {
            let at = atmosphere + 2 * core;
            let last = vectors(at + 3 * cells);
            let saved = Saved {
                carry_e: air_state[atmosphere..atmosphere + core].to_vec(),
                carry_w: air_state[atmosphere + core..atmosphere + 2 * core].to_vec(),
                stress_sum: vectors(at),
                stress_count: air_state[at + 6 * cells] as u32,
            };
            let circulation = Circulation::resume_stress(
                &grid,
                &setup,
                &start.temperature,
                &ledger.means,
                &psi,
                &last,
            );
            (Some(saved), circulation)
        } else {
            (
                None,
                Circulation::resume(&grid, &setup, &start.temperature, &ledger.means, &psi),
            )
        };
        let parts = Parts {
            state,
            moisture,
            ledger,
            circulation,
            air,
            spin_up_air,
            saved,
        };
        Ok(CoreModel::build(grid, setup, parts))
    }

    /// The bytes that the run allocates on the heap.
    pub fn heap_bytes(&self) -> u64 {
        let f64s = [
            &self.sun,
            &self.lap,
            &self.rhs,
            &self.out_t,
            &self.out_ice,
            &self.out_q,
            &self.out_veg,
            &self.precip,
            &self.snowfall,
            &self.runoff,
            &self.evaporation,
            &self.cloud,
            &self.t2m,
        ]
        .iter()
        .map(|v| v.capacity())
        .chain(self.out_circulation.iter().map(Vec::capacity))
        .sum::<usize>();
        let own = f64s * 8
            + self.stress_sum.capacity() * size_of::<Vector>()
            + self.water.capacity() * size_of::<Water>();
        own as u64
            + self.setup.heap_bytes()
            + self.state.heap_bytes()
            + self.ledger.heap_bytes()
            + self.grid.heap_bytes()
            + self.ocean.heap_bytes()
            + self.circulation.heap_bytes()
            + self.air.heap_bytes()
            + self.blocks.heap_bytes()
            + self.downscale.heap_bytes()
            + self.cell_air.heap_bytes()
            + self.moisture.heap_bytes()
    }
}

/// The kind of air that a run has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AirKind {
    /// The statistical-dynamical air of tier 2, a fast preview.
    Preview,
    /// The primitive-equation core.
    Core,
}

impl AirKind {
    /// The face size from which a run has the core.
    pub const CORE_FROM: usize = 64;

    /// The kind that the default constructors choose at the face size
    /// `face_size`: the preview below [`AirKind::CORE_FROM`], the core from it.
    pub fn for_face_size(face_size: usize) -> AirKind {
        if face_size < AirKind::CORE_FROM {
            AirKind::Preview
        } else {
            AirKind::Core
        }
    }
}

/// A run of the model on one world, on the CPU, with the preview or with the
/// core.
///
/// [`Model::new`] and [`Model::with_params`] choose the air by the face size:
/// the preview below [`AirKind::CORE_FROM`] (the Coarse grid, and the small
/// grids of the tests), the core from it. An explicit core grid
/// ([`Model::with_core`], [`Model::unspun`], and [`Model::restore_with_core`])
/// always gives the core, at any face size. A restore keeps the kind of the
/// saved air: a saved preview restores as a preview, and a saved core as a
/// core. A saved preview does not load on an explicit core. A state with no
/// saved air, or with an air of another size, restores with a cold start of the
/// air of the default kind.
///
/// The parts that only the core has (`atmosphere`, `cell_air`, `blocks`,
/// `core_steps`, `step_air`, `step_surface`) panic on a preview.
pub enum Model {
    Core(Box<CoreModel>),
    Preview(Box<PreviewModel>),
}

macro_rules! both {
    ($($(#[$m:meta])* fn $name:ident(&self $(, $arg:ident: $ty:ty)*) $(-> $ret:ty)?;)*) => {
        $($(#[$m])* pub fn $name(&self $(, $arg: $ty)*) $(-> $ret)? {
            match self {
                Model::Core(m) => m.$name($($arg),*),
                Model::Preview(m) => m.$name($($arg),*),
            }
        })*
    };
}

impl Model {
    /// A run that starts at the local radiative balance of each cell.
    pub fn new(world: &World, face_size: usize) -> Model {
        Model::with_params(world, face_size, Params::earth())
    }

    pub fn with_params(world: &World, face_size: usize, params: Params) -> Model {
        match AirKind::for_face_size(face_size) {
            AirKind::Preview => Model::Preview(Box::new(PreviewModel::with_params(
                world, face_size, params,
            ))),
            AirKind::Core => {
                Model::Core(Box::new(CoreModel::with_params(world, face_size, params)))
            }
        }
    }

    /// A run with the core on the grid of `core_n` cells along a face, which
    /// divides `face_size`, at any face size.
    pub fn with_core(world: &World, face_size: usize, params: Params, core_n: usize) -> Model {
        Model::Core(Box::new(CoreModel::with_core(
            world, face_size, params, core_n,
        )))
    }

    /// A run with the core on its default grid, at any face size.
    pub fn new_core(world: &World, face_size: usize) -> Model {
        Model::with_core(world, face_size, Params::earth(), default_core(face_size))
    }

    /// A run of the core with no spin-up of the air.
    pub fn unspun(world: &World, face_size: usize, core_n: usize) -> Model {
        Model::Core(Box::new(CoreModel::unspun(world, face_size, core_n)))
    }

    /// A run that continues a saved state on `world`.
    pub fn restore(world: &World, state: RunState) -> Result<Model, String> {
        Model::restore_with_core(world, state, None)
    }

    /// The same with the core grid `core_n`, or the kind of the saved air if
    /// `None`.
    pub fn restore_with_core(
        world: &World,
        mut state: RunState,
        core_n: Option<usize>,
    ) -> Result<Model, String> {
        let n = state.face_size;
        let core_len = air_state_len(n);
        if state.air.last() == Some(&PREVIEW_TAG) && state.air.len() != core_len {
            if core_n.is_some() {
                return Err("A saved preview run does not load on the core.".to_owned());
            }
            state.air.pop();
            return PreviewModel::restore(world, state).map(|m| Model::Preview(Box::new(m)));
        }
        let kind = if core_n.is_some() || state.air.len() == core_len {
            AirKind::Core
        } else {
            AirKind::for_face_size(n)
        };
        match kind {
            AirKind::Preview => {
                PreviewModel::restore(world, state).map(|m| Model::Preview(Box::new(m)))
            }
            AirKind::Core => {
                CoreModel::restore_with_core(world, state, core_n).map(|m| Model::Core(Box::new(m)))
            }
        }
    }

    /// The kind of air of the run.
    pub fn air_kind(&self) -> AirKind {
        match self {
            Model::Core(_) => AirKind::Core,
            Model::Preview(_) => AirKind::Preview,
        }
    }

    /// The run if it has the core.
    pub fn as_core(&self) -> Option<&CoreModel> {
        match self {
            Model::Core(m) => Some(m),
            Model::Preview(_) => None,
        }
    }

    fn core(&self) -> &CoreModel {
        self.as_core()
            .expect("The run has the preview, not the core.")
    }

    fn core_mut(&mut self) -> &mut CoreModel {
        match self {
            Model::Core(m) => m,
            Model::Preview(_) => panic!("The run has the preview, not the core."),
        }
    }

    /// Advances the run by one step.
    pub fn step(&mut self) {
        match self {
            Model::Core(m) => m.step(),
            Model::Preview(m) => m.step(),
        }
    }

    /// Advances the run by up to `steps` steps, and stops early when the
    /// run ends. Returns the steps that it took.
    pub fn run(&mut self, steps: u64) -> u64 {
        match self {
            Model::Core(m) => m.run(steps),
            Model::Preview(m) => m.run(steps),
        }
    }

    pub fn set_settings_key(&mut self, key: u64) {
        match self {
            Model::Core(m) => m.set_settings_key(key),
            Model::Preview(m) => m.set_settings_key(key),
        }
    }

    /// The energy and the water that the run holds, and what crossed its
    /// boundary. The preview does not keep the budget and gives zeros.
    pub fn budget(&mut self) -> Budget {
        match self {
            Model::Core(m) => m.budget(),
            Model::Preview(_) => Budget::default(),
        }
    }

    /// The first half of a core step.
    pub fn step_air(&mut self) {
        self.core_mut().step_air();
    }

    /// The second half of a core step.
    pub fn step_surface(&mut self) -> (f64, f64) {
        self.core_mut().step_surface()
    }

    /// The atmosphere of a core run.
    pub fn atmosphere(&self) -> &Air {
        self.core().atmosphere()
    }

    pub fn atmosphere_mut(&mut self) -> &mut Air {
        self.core_mut().atmosphere_mut()
    }

    /// The air of each cell in the last step of a core run.
    pub fn cell_air(&self) -> &CellAir {
        self.core().cell_air()
    }

    /// The surface of each core cell in the last step of a core run.
    pub fn blocks(&self) -> &SurfaceBlocks {
        self.core().blocks()
    }

    /// The steps of the core in the last model step.
    pub fn core_steps(&self) -> usize {
        self.core().core_steps()
    }

    both! {
        fn end(&self) -> Option<RunEnd>;
        fn years(&self) -> &[YearSummary];
        fn settings_key(&self) -> u64;
        fn grid(&self) -> &Grid;
        fn params(&self) -> &Params;
        fn setup(&self) -> &Setup;
        fn state(&self) -> &State;
        fn circulation(&self) -> &Circulation;
        fn ledger(&self) -> &Ledger;
        fn dt_s(&self) -> f64;
        fn step_count(&self) -> u64;
        fn year(&self) -> u64;
        fn month(&self) -> usize;
        fn iterations(&self) -> usize;
        fn means(&self) -> &Means;
        fn sea_level_temperature_k(&self) -> &[f64];
        fn ground_temperature_k(&self) -> &[f64];
        fn ice_fraction(&self) -> &[f64];
        fn ice_m(&self) -> &[f64];
        fn snow_kg(&self) -> &[f64];
        fn water(&self) -> &WaterState;
        fn precipitation_mm_day(&self) -> &[f64];
        fn snowfall_mm_day(&self) -> &[f64];
        fn runoff_mm_day(&self) -> &[f64];
        fn air_flux(&self) -> &[f64];
        fn evaporation(&self) -> &[f64];
        fn air_2m_k(&self) -> &[f64];
        fn cloud_cover(&self) -> &[f64];
        fn ice_cover(&self, out: &mut [f64]);
        fn height_m(&self) -> &[f64];
        fn land(&self) -> &[bool];
        fn surface_temperature_c(&self, out: &mut [f64]);
        fn mean_olr(&self) -> f64;
        fn global_mean(&self, values: &[f64]) -> f64;
        fn snapshot(&self) -> RunState;
        fn heap_bytes(&self) -> u64;
    }

    #[cfg(test)]
    pub(crate) fn years_capacity(&self) -> usize {
        match self {
            Model::Core(m) => m.years_capacity(),
            Model::Preview(m) => m.years_capacity(),
        }
    }
}
