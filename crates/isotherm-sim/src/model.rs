//! The climate model on the CPU: its constants, its saved state, and the run
//! with the statistical-dynamical air of [`crate::preview`].

use isotherm_fields::{Means, Output};
use isotherm_world::{Atmosphere, World};

use crate::circulation::Circulation;
use crate::grid::Grid;
use crate::ledger::Ledger;
use crate::preview::PreviewModel;
use crate::progress::{ClearSky, RunEnd, YearSummary};
use crate::setup::{Setup, State};
pub use crate::setup::{cell_heights, land_cells};
use crate::water::WaterState;
use crate::zonal::Closure;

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
    /// The drop of the albedo of bare sea ice and of the snow on it, in each
    /// band, at the melting point. The drop grows over the last kelvin below
    /// the melting point.
    pub albedo_melt_ice: [f64; 2],
    pub albedo_melt_snow: [f64; 2],
    /// The speed of the drift of the sea ice over the speed of the wind at
    /// 10 m, and the angle of the drift to the right of the wind in the
    /// north and to the left in the south, in degrees: about 2 % and 20° to
    /// 40° (Nansen 1902), and `a_h` and `θ_h` of Eq. 8 of Brunette et al.
    /// (2022) without its term of the thickness.
    pub ice_drift_factor: f64,
    pub ice_drift_angle_deg: f64,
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
    /// The surface resistance of vegetation with wet soil, in s/m.
    pub surface_resistance_s_m: f64,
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
    /// The diffusivity of the thickness over `d0`, the width of the
    /// smoothing of the interface, and the distance of the breaking of the
    /// Rossby waves, of the eddy closure of the zonal model.
    pub eddy_factor: f64,
    pub smooth_width: f64,
    pub break_distance: f64,
    /// The exponent of the gradient of the temperature in the diffusivity,
    /// after Lu et al. (2022).
    pub eddy_exponent: f64,
    /// The exponent of the latitude shape of the vapor eddy diffusivity.
    /// The value 1 is the mixing-length form K = σ L² (Green 1970;
    /// Stone 1972).
    pub vapor_exponent: f64,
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
    /// The Priestley–Taylor factor `α` of the bound on the evaporation of
    /// the open sea.
    pub priestley_taylor: f64,
    /// The field capacity of the soil bucket, `W_fc`, in kg/m².
    pub field_capacity_kg: f64,
    /// The share of the field capacity above which the soil is wet.
    pub wet_share: f64,
    /// The time scale of rain, `τ_P`, in s.
    pub rain_time_s: f64,
    /// The relative humidity above which water falls.
    pub rain_humidity: f64,
    /// The half-width of the spread of the humidity inside a cell, as a
    /// share of the saturation humidity, after Smith (1990).
    pub rain_spread: f64,
    /// The relative humidity `r_max` at which all of the water that enters
    /// a column falls as rain, after Willeit et al. (2022).
    pub rain_max_humidity: f64,
    /// The factor of the convergence of the humidity in the rain.
    pub convergence_factor: f64,
    /// The rate at which the water of the air over land falls as rain at
    /// saturation, `1 / τ_p`, in 1/s, after Willeit et al. (2022).
    pub drizzle_rate: f64,
    /// The height to which the near-surface air rises dry-adiabatically
    /// for the relative humidity of the rain, in m.
    pub rain_lift_m: f64,
    /// The factor of the time of the rain in the lift of the air on a
    /// slope.
    pub orographic: f64,
    /// The critical relative humidity of clouds over still air, and its
    /// change where the air rises or sinks at much more than
    /// `cloud_speed`, in m/s.
    pub cloud_humidity: f64,
    pub cloud_humidity_shift: f64,
    pub cloud_speed: f64,
    /// The depth of the boundary layer, in m, whose convergence lifts the
    /// air at its top, and whose heat the wind of the lower layer carries.
    pub boundary_layer_m: f64,
    /// The cloud of convection, `a + b ln P` with `P` in mm/day, and its
    /// largest value.
    pub convective_cloud: [f64; 2],
    pub max_convective_cloud: f64,
    /// The share of the light that one pass through clear air reflects.
    /// `air_reflectance` is the reflection at the cloud cover `mean_cloud`,
    /// with the clouds of [`cloud_reflectance`].
    pub clear_reflectance: f64,
    pub mean_cloud: f64,
    /// The infrared optical depth of a full cloud cover outside the window
    /// band.
    pub cloud_tau: f64,
    /// The optical depth of a cloud in the visible band, and the asymmetry
    /// factor of its droplets. They set the share of the light that a
    /// cloud reflects, [`cloud_reflectance`].
    pub cloud_optical_depth: f64,
    pub cloud_asymmetry: f64,
    /// The edges of the window band of the infrared, in m.
    pub window_m: [f64; 2],
    /// The optical depth of the ozone in the window band.
    pub ozone_tau: f64,
    /// The self-continuum of water vapor in the window band at 296 K, in
    /// m² per molecule and atm, and the exponent of its temperature
    /// dependence `(296 K / T)^n`.
    pub continuum: f64,
    pub continuum_exponent: f64,
    /// The height of the tops of the clouds above the surface, in m.
    pub cloud_top_m: f64,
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

/// The share of the light that a cloud of the optical depth `tau` and the
/// asymmetry factor `g` reflects: the two-stream reflection of a layer that
/// scatters and does not absorb, `γ₁ τ / (1 + γ₁ τ)`, with `γ₁ = 3 (1 − g) / 4`
/// of the Eddington approximation (Meador and Weaver 1980). It is the mean
/// of their direct-beam reflection (Eq. 24) over the angle of the sun.
pub fn cloud_reflectance(tau: f64, g: f64) -> f64 {
    let gamma = 0.75 * (1.0 - g);
    gamma * tau / (1.0 + gamma * tau)
}

impl Params {
    pub fn earth() -> Params {
        let clear_reflectance = 0.107;
        let mean_cloud = 0.6;
        let cloud_optical_depth = 3.7;
        let cloud_asymmetry = 0.85;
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
            albedo_melt_ice: [0.075, 0.075],
            albedo_melt_snow: [0.10, 0.15],
            ice_drift_factor: 0.02,
            ice_drift_angle_deg: 25.0,
            air_reflectance: clear_reflectance
                + mean_cloud * cloud_reflectance(cloud_optical_depth, cloud_asymmetry),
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
            surface_resistance_s_m: 70.0,
            screen_weight: 0.55,
            tau0: 0.23,
            k_co2: 5.35 / 110.0,
            k_ch4: 1.14 / 110.0,
            k_h2o: 0.25,
            q_ref: 1e-3,
            co2_ref_ppm: 280.0,
            ch4_ref_ppm: 0.722,
            pressure_exponent: 2.0,
            d0: 0.88e6,
            eddy_factor: Closure::EARTH.eddy_factor,
            smooth_width: Closure::EARTH.smooth_width,
            break_distance: Closure::EARTH.break_distance,
            ocean_diffusivity: 2.6e3,
            ocean_deep_m: 350.0,
            eddy_exponent: 2.0,
            vapor_exponent: 1.0,
            reference_gradient: 6.3e-6,
            current_heat: 1.0,
            max_rotation_factor: 100.0,
            omega0: 7.292e-5,
            g0: 9.81,
            humidity_depth_m: 2400.0,
            transport_depth_m: 1500.0,
            exchange: 1.3e-3,
            gust_m_s: 5.0,
            priestley_taylor: 1.26,
            field_capacity_kg: 150.0,
            wet_share: 0.75,
            rain_time_s: 7200.0,
            rain_humidity: 0.95,
            rain_spread: 0.15,
            rain_max_humidity: 0.95,
            convergence_factor: 1.0,
            drizzle_rate: 2.315e-7,
            rain_lift_m: 300.0,
            orographic: 1.5,
            cloud_humidity: 0.25,
            cloud_humidity_shift: 0.1,
            cloud_speed: 0.01,
            boundary_layer_m: 1500.0,
            convective_cloud: [0.245, 0.125],
            max_convective_cloud: 0.8,
            clear_reflectance,
            mean_cloud,
            cloud_optical_depth,
            cloud_asymmetry,
            cloud_tau: 0.22,
            window_m: [8e-6, 12e-6],
            ozone_tau: 0.2,
            continuum: 1.5e-26,
            continuum_exponent: 6.0,
            cloud_top_m: 4077.0,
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

    /// [`Params::albedo_through`] with the absorption `absorb` of one pass.
    pub fn albedo_with(
        &self,
        surface: [f64; 2],
        visible: f64,
        mass: f64,
        reflection: f64,
        absorb: f64,
    ) -> f64 {
        let r = reflection * mass;
        let t = 1.0 - r - absorb;
        let band = |a: f64| r + a * t * t / (1.0 - a * r);
        visible * band(surface[0]) + (1.0 - visible) * band(surface[1])
    }

    /// [`Params::ground_share_through`] with the absorption `absorb` of one pass.
    pub fn ground_share_with(
        &self,
        surface: [f64; 2],
        visible: f64,
        mass: f64,
        reflection: f64,
        absorb: f64,
    ) -> f64 {
        let r = reflection * mass;
        let t = 1.0 - r - absorb;
        let band = |a: f64| t * (1.0 - a) / (1.0 - a * r);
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
    /// The state of the air. Empty in an older world file.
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
    pub clear: ClearSky,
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
            clear: ledger.clear,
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
            clear: self.clear,
        };
        Ok((state, ledger))
    }

    /// The share of the volume of the sea ice in the cells whose floes are
    /// thicker than `limit_m`, and the thickness of the thickest floes, in
    /// m. The floes of a cell are its ice over its share under ice.
    pub fn thick_ice(&self, grid: &Grid, limit_m: f64) -> (f64, f64) {
        let (mut all, mut thick, mut most) = (0.0, 0.0, 0.0_f64);
        for (i, (&ice, &a)) in self.ice_m.iter().zip(&self.ice_fraction).enumerate() {
            if ice <= 0.0 || a <= 0.0 {
                continue;
            }
            let volume = ice * grid.area(i);
            let floe = ice / a;
            all += volume;
            if floe > limit_m {
                thick += volume;
            }
            most = most.max(floe);
        }
        (if all > 0.0 { thick / all } else { 0.0 }, most)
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
/// ocean, the circulation, the transport, and the air: the terrain, the
/// state, the water, the coupling, and the outputs.
pub const F64_PER_CELL: usize = 62 + 2 * SNOW_BANDS;

pub use crate::preview::untag_air;

/// A run of the model on one world, on the CPU, with the statistical-dynamical
/// air of [`PreviewModel`].
///
/// A restore keeps a saved air of the same size. A state with no saved air,
/// or with the air of another model or size, restores with a cold start of
/// the air.
pub struct Model(Box<PreviewModel>);

macro_rules! delegate {
    ($($(#[$m:meta])* fn $name:ident(&self $(, $arg:ident: $ty:ty)*) $(-> $ret:ty)?;)*) => {
        $($(#[$m])* pub fn $name(&self $(, $arg: $ty)*) $(-> $ret)? {
            self.0.$name($($arg),*)
        })*
    };
}

impl Model {
    /// A run that starts at the local radiative balance of each cell.
    pub fn new(world: &World, face_size: usize) -> Model {
        Model::with_params(world, face_size, Params::earth())
    }

    pub fn with_params(world: &World, face_size: usize, params: Params) -> Model {
        Model(Box::new(PreviewModel::with_params(
            world, face_size, params,
        )))
    }

    /// A run that continues a saved state on `world`.
    pub fn restore(world: &World, state: RunState) -> Result<Model, String> {
        PreviewModel::restore(world, state).map(|m| Model(Box::new(m)))
    }

    /// Advances the run by one step.
    pub fn step(&mut self) {
        self.0.step();
    }

    /// Advances the run by up to `steps` steps, and stops early when the
    /// run ends. Returns the steps that it took.
    pub fn run(&mut self, steps: u64) -> u64 {
        self.0.run(steps)
    }

    pub fn set_settings_key(&mut self, key: u64) {
        self.0.set_settings_key(key);
    }

    delegate! {
        /// The times of the parts of the steps so far.
        fn timing(&self) -> &crate::Timing;
        fn end(&self) -> Option<RunEnd>;
        fn failure(&self) -> Option<String>;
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
        fn surface_light_w(&self) -> &[f64];
        fn ground_bound(&self) -> &[f64];
        fn evaporation_capped(&self) -> &[f64];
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
        self.0.years_capacity()
    }
}
