//! The diagnostic climate: the twelve monthly means of a planet, with no
//! time steps. Each stage answers one question from the results of the
//! stages before it: the temperature, the air masses, the pressure and the
//! wind, the currents, and the water. `docs/isotherm/SCIENCE.md` gives the
//! equations and their sources.

#![allow(clippy::needless_range_loop)]

pub mod air;
pub mod ebm;
pub mod sea;
pub mod water;
pub mod wind;

use std::time::Instant;

use isotherm_fields::{Field, Output};
use isotherm_world::World;

use crate::circulation::east_north;
use crate::grid::{Vector, add, dot, scale};
use crate::{Grid, Params, Setup};

/// The freezing point of sea water, in K.
pub(crate) const SEA_FREEZE_K: f64 = 271.35;

/// The settings of the diagnostic climate.
#[derive(Clone, Debug)]
pub struct Tune {
    /// The diffusivity of heat on the unit sphere of the Earth, in
    /// W/(m² K) (North et al. 1981).
    pub diffusion: f64,
    /// The albedo of a high and of a low cloud at the mean zenith angle of
    /// the light. They give Earth the planetary albedo of 0.291 (Loeb et
    /// al. 2018).
    pub cloud_albedo: f64,
    pub low_cloud_albedo: f64,
    /// The albedo of land with seasonal snow, and of an ice sheet.
    pub land_snow_albedo: f64,
    pub ice_sheet_albedo: f64,
    /// The rounds of the temperature, the wind, and the currents.
    pub rounds: usize,
    /// The length over which the share of sea around a cell is taken, in m.
    pub sea_share_m: f64,
    /// The buoyancy frequency, in 1/s, and the temperature of the scale
    /// height, in K, of the Rossby radius.
    pub buoyancy: f64,
    pub scale_temperature_k: f64,
    /// The height of the tropopause, in m.
    pub tropopause_m: f64,
    /// The factor of the width of the Hadley cell. It sets the yearly edge
    /// of Earth to the crest of the zonal-mean sea-level pressure of ERA5,
    /// about 33°: 30.8° N in January and 36.2° N in July, 35.0° S and
    /// 28.6° S.
    pub hadley_scale: f64,
    /// The heat that the mean circulation of the Hadley cells carries, as
    /// a share of the heat of the eddies: about 2 at 15° (Trenberth and
    /// Stepaniak 2003).
    pub hadley_mixing: f64,
    /// The share of the seasonal shift of the warm crest by which the
    /// edges of the Hadley cells move. From January to July, the crests of
    /// the zonal-mean sea-level pressure of ERA5 move 5.4° in the north and
    /// 6.4° in the south, and the warm crest about 29°.
    pub hadley_shift: f64,
    /// The width of the Ferrel cell, in degrees.
    pub ferrel_deg: f64,
    /// The pressure of the belts, in hPa.
    pub high_hpa: f64,
    pub low_hpa: f64,
    pub polar_hpa: f64,
    /// The power of the share of sea in the depth of a subpolar low.
    pub low_sea_power: f64,
    /// The power of the yearly contrast in the depth of a subpolar low. The
    /// depth grows less than in proportion to the contrast. With observed
    /// temperatures, the value puts the zonal trough of the south at 65 to
    /// 70° S, 29 to 31 hPa below the highs, as in ERA5.
    pub low_contrast_power: f64,
    /// The contrast from the tropics to the pole at which the belts have
    /// their pressure.
    pub reference_contrast: f64,
    /// The extra pressure of a subtropical high over the sea, and its
    /// half width in degrees.
    pub ocean_high_hpa: f64,
    pub high_width_deg: f64,
    /// The pressure of a thermal low or high for each K of anomaly.
    pub thermal_hpa_per_k: f64,
    pub heat_low_boost: f64,
    pub cold_high_boost: f64,
    /// The friction of the surface wind, in 1/s.
    pub friction_land: f64,
    pub friction_sea: f64,
    /// The ratio of the surface wind to the wind of the friction layer.
    pub surface_wind: f64,
    /// The depth of the friction layer, in m (Stull 1988, section 1.1),
    /// and the blending height of the 10 m wind over land, in m (ECMWF IFS
    /// Cy41r2, part IV, equation 3.91).
    pub layer_m: f64,
    pub blend_m: f64,
    /// The roughness lengths, in m. The land of a cell mixes forests
    /// (2 m) and crops and grass (0.2 to 0.5 m) (IFS Cy41r2, part IV, table
    /// 8.3), and the rough parts set its drag (section 3.10). The open
    /// terrain of the 10 m wind has 0.03 m (equation 3.91). The sea has
    /// `α_Ch u*² / g` with `α_Ch = 0.018` (equation 3.26) and `u* = 0.3 m/s`.
    pub roughness_land_m: f64,
    pub roughness_open_m: f64,
    pub roughness_sea_m: f64,
    /// The time scales of the air masses, in days.
    pub air_sea_days: f64,
    pub air_sunlit_days: f64,
    pub air_dark_days: f64,
    pub air_sweeps: usize,
    /// The length of the trace of a current, in m, the speed below which
    /// a current carries less heat, in m/s, and the share of the anomaly
    /// that the sea keeps.
    pub current_trace_m: f64,
    pub current_fade_m_s: f64,
    pub current_keep: f64,
    /// The heat of the overturning, in W, its length, in m, and the
    /// latitude of the polar sea, in degrees.
    pub overturning_w: f64,
    pub overturning_length_m: f64,
    pub polar_sea_deg: f64,
    /// The humidity scale height, in m. Zero takes the one of the planet.
    pub humidity_depth_m: f64,
    /// The eddy viscosity of the Ekman layer, in m²/s, and the top of the
    /// layer that the wind across the isobars fills, in m. Zero viscosity
    /// takes the friction layer.
    pub ekman_viscosity: f64,
    pub inflow_top_m: f64,
    /// The reach of the blocking of the low air by a mountain step, as a
    /// share of the deformation radius `N Δh / √(f² + r²)`. Zero turns the
    /// blocking off.
    pub barrier_reach: f64,
    /// The bulk surface resistance of land to evaporation, in s/m, at the
    /// best temperature. Zero takes Priestley and Taylor (1972).
    pub surface_resistance: f64,
    /// The heat that goes into the ground of land per kelvin of the rise of
    /// the temperature over two months, in MJ/(m² day K).
    pub ground_heat: f64,
    /// The smallest eddy diffusivity, in m²/s, and the mixing length of
    /// the eddies, in m.
    pub eddy_min: f64,
    pub eddy_length_m: f64,
    /// The variance of the column relative humidity within a month for
    /// each unit of the deficit below the critical humidity `spread_top`,
    /// over the sea and over wet land, and the largest spread.
    pub deficit_spread: f64,
    pub deficit_spread_land: f64,
    pub spread_max: f64,
    pub spread_top: f64,
    /// The time scale of the rain at saturation, in hours, and the
    /// steepness of the rain in the column relative humidity.
    pub rain_hours: f64,
    pub rain_steepness: f64,
    /// The drop of the rain for each hPa of pressure above the zonal mean.
    pub subsidence_per_hpa: f64,
    /// The gust speed of the evaporation, in m/s.
    pub gust_m_s: f64,
    /// The share of the absorbed light that the surface absorbs, and the
    /// net longwave of the surface as a share of `σ T⁴`.
    pub surface_share: f64,
    pub net_longwave: f64,
    /// The water that the soil holds, in mm, and the melt of snow, in mm
    /// for each K and day.
    pub soil_mm: f64,
    pub melt_mm_per_k_day: f64,
    pub water_newton: usize,
    pub water_corrections: usize,
    pub water_tolerance: f64,
    /// The factor of the departure of the cloud cover from its mean, and
    /// the monthly rain of the scale of the cloud, in mm.
    pub cloud_spread: f64,
    /// The lapse rate of the temperature of the air over the ground, in
    /// K/m. It is smaller than that of the free air, because the slopes
    /// heat the air on them: about 5 K/km in the yearly mean (Barry 2008,
    /// chapter 2; Rolland 2003; Kattel et al. 2013).
    pub surface_lapse: f64,
    pub cloud_rain_mm: f64,
    /// The share of the change of the fields that feed back from one
    /// round to the next that each round takes.
    pub round_relax: f64,
    /// The rounds of the albedo of snow and ice, and the share of the
    /// change of the albedo that each round takes.
    pub albedo_rounds: usize,
    pub albedo_relax: f64,
}

/// The settings come from the literature. Those with a published range
/// are fitted within it, so that the climate classes of each continent
/// and of 12 regions of Earth agree with those of Beck et al. (2018),
/// with each region weighted equally.
impl Default for Tune {
    fn default() -> Tune {
        Tune {
            diffusion: 0.58,
            cloud_albedo: 0.3325,
            low_cloud_albedo: 0.3375,
            land_snow_albedo: 0.56,
            ice_sheet_albedo: 0.82,
            rounds: 5,
            sea_share_m: 1.5e6,
            buoyancy: 0.01,
            scale_temperature_k: 280.0,
            tropopause_m: 15e3,
            hadley_shift: 0.18,
            hadley_scale: 0.99,
            hadley_mixing: 2.0,
            ferrel_deg: 32.0,
            high_hpa: 8.0,
            low_hpa: 40.0,
            polar_hpa: 5.0,
            low_sea_power: 2.0,
            low_contrast_power: 0.5,
            reference_contrast: 0.15,
            ocean_high_hpa: 6.0,
            high_width_deg: 15.0,
            thermal_hpa_per_k: 1.0,
            heat_low_boost: 1.0,
            cold_high_boost: 0.7,
            barrier_reach: 1.0,
            surface_resistance: 85.0,
            ground_heat: 0.07,
            friction_land: 5e-5,
            friction_sea: 2.325e-5,
            surface_wind: 0.8,
            layer_m: 1000.0,
            blend_m: 40.0,
            roughness_land_m: 1.0,
            roughness_open_m: 0.03,
            roughness_sea_m: 1.65e-4,
            air_sea_days: 1.0,
            air_sunlit_days: 0.5,
            air_dark_days: 4.0,
            air_sweeps: 200,
            current_trace_m: 1.5e6,
            current_fade_m_s: 0.005,
            current_keep: 0.6,
            overturning_w: 1.0e15,
            overturning_length_m: 2.5e6,
            polar_sea_deg: 70.0,
            humidity_depth_m: 2500.0,
            ekman_viscosity: 5.0,
            inflow_top_m: 2000.0,
            eddy_min: 2e5,
            eddy_length_m: 5e5,
            deficit_spread: 0.04,
            deficit_spread_land: 0.06,
            spread_max: 0.18,
            spread_top: 0.8,
            rain_hours: 4.5,
            rain_steepness: 13.3,
            subsidence_per_hpa: 0.1,
            gust_m_s: 3.0,
            surface_share: 0.665,
            net_longwave: 0.16,
            soil_mm: 150.0,
            melt_mm_per_k_day: 4.0,
            water_newton: 30,
            water_corrections: 12,
            water_tolerance: 0.05,
            cloud_spread: 0.6,
            surface_lapse: 5.0e-3,
            cloud_rain_mm: 100.0,
            round_relax: 0.5,
            albedo_rounds: 8,
            albedo_relax: 0.7,
        }
    }
}

macro_rules! settings {
    ($($name:ident),* $(,)?) => {
        impl Tune {
            /// Sets the setting `name` to `value`.
            pub fn set(&mut self, name: &str, value: f64) -> Result<(), String> {
                match name {
                    $(stringify!($name) => self.$name = value as _,)*
                    _ => return Err(format!("There is no setting {name}.")),
                }
                Ok(())
            }
        }
    };
}

settings!(
    diffusion,
    rounds,
    sea_share_m,
    buoyancy,
    scale_temperature_k,
    tropopause_m,
    hadley_scale,
    hadley_mixing,
    hadley_shift,
    ferrel_deg,
    high_hpa,
    low_hpa,
    polar_hpa,
    low_sea_power,
    low_contrast_power,
    reference_contrast,
    ocean_high_hpa,
    high_width_deg,
    thermal_hpa_per_k,
    heat_low_boost,
    cold_high_boost,
    friction_land,
    friction_sea,
    surface_wind,
    layer_m,
    blend_m,
    roughness_land_m,
    roughness_open_m,
    roughness_sea_m,
    air_sea_days,
    air_sunlit_days,
    air_dark_days,
    air_sweeps,
    current_trace_m,
    current_fade_m_s,
    current_keep,
    overturning_w,
    overturning_length_m,
    polar_sea_deg,
    humidity_depth_m,
    ekman_viscosity,
    inflow_top_m,
    barrier_reach,
    surface_resistance,
    ground_heat,
    eddy_min,
    eddy_length_m,
    deficit_spread,
    deficit_spread_land,
    spread_max,
    spread_top,
    rain_hours,
    rain_steepness,
    subsidence_per_hpa,
    gust_m_s,
    surface_share,
    net_longwave,
    soil_mm,
    melt_mm_per_k_day,
    water_newton,
    water_corrections,
    water_tolerance,
    cloud_spread,
    surface_lapse,
    cloud_rain_mm,
    cloud_albedo,
    low_cloud_albedo,
    land_snow_albedo,
    ice_sheet_albedo,
    albedo_rounds,
    albedo_relax,
    round_relax,
);

impl Tune {
    /// The default settings, with the settings of `text` in the form
    /// `name=value,name=value`.
    pub fn parse(text: &str) -> Result<Tune, String> {
        let mut tune = Tune::default();
        for part in text.split(',').filter(|p| !p.trim().is_empty()) {
            let (name, value) = part
                .split_once('=')
                .ok_or(format!("{part} has no value."))?;
            let value: f64 = value.trim().parse().map_err(|e| format!("{part}: {e}"))?;
            tune.set(name.trim(), value)?;
        }
        Ok(tune)
    }
}

/// The result of the diagnostic climate.
pub struct Climate {
    /// The face size of the grid.
    pub n: usize,
    pub fields: Vec<(Output, Field)>,
    /// The time of each stage, in s.
    pub times: Vec<(&'static str, f64)>,
    /// The months whose water did not settle, from 0 for January.
    pub unsettled: Vec<usize>,
}

/// The planet on one grid, and the fields that each stage adds.
pub struct Planet {
    pub grid: Grid,
    pub setup: Setup,
    pub lat: Vec<f64>,
    pub east: Vec<Vector>,
    pub north: Vec<Vector>,
    /// The monthly mean insolation at the top of the air, in W/m².
    pub insolation: [Vec<f64>; 12],
    /// The cosine of the zenith angle of the sun, weighted by the light,
    /// of each month.
    pub zenith: [Vec<f64>; 12],
    /// The global mean surface temperature of the gray balance, in K.
    pub reference_k: f64,
}

impl Planet {
    pub fn new(world: &World, n: usize, params: Params) -> Planet {
        let grid = Grid::new(n);
        let setup = Setup::new(world, &grid, params);
        let cells = grid.len();
        let lat = (0..cells).map(|i| grid.lat_lon(i).0).collect();
        let (east, north) = (0..cells).map(|i| east_north(grid.center(i))).unzip();
        let period = setup.sky.period_s();
        const PARTS: usize = 6;
        let dt = period / (12 * PARTS) as f64;
        let mut part = vec![0.0; cells];
        let insolation = std::array::from_fn(|m| {
            let mut sum = vec![0.0; cells];
            for k in 0..PARTS {
                let t0 = (m * PARTS + k) as f64 * dt;
                crate::sun::insolation(&setup.sky, &grid, t0, dt, &mut part);
                for (s, p) in sum.iter_mut().zip(&part) {
                    *s += p / PARTS as f64;
                }
            }
            sum
        });
        let reference_k =
            crate::summary::gray_surface_k(&world.planet, &setup.params).unwrap_or(288.0);
        let zenith = std::array::from_fn(|m| {
            let t = (m as f64 + 0.5) * period / 12.0;
            let dec = setup.sky.sun_at(t).declination;
            lat_of(&grid).map(|phi| weighted_zenith(phi, dec)).collect()
        });
        Planet {
            zenith,
            reference_k,
            grid,
            setup,
            lat,
            east,
            north,
            insolation,
        }
    }

    pub fn len(&self) -> usize {
        self.grid.len()
    }

    pub fn is_empty(&self) -> bool {
        self.grid.len() == 0
    }
}

fn lat_of(grid: &Grid) -> impl Iterator<Item = f64> + '_ {
    (0..grid.len()).map(|i| grid.lat_lon(i).0)
}

/// The mean cosine of the zenith angle over a day at the latitude `phi`
/// with the declination `dec`, weighted by the light.
pub fn weighted_zenith(phi: f64, dec: f64) -> f64 {
    let (a, b) = (phi.sin() * dec.sin(), phi.cos() * dec.cos());
    let h0 = if b.abs() < 1e-12 {
        if a > 0.0 { std::f64::consts::PI } else { 0.0 }
    } else {
        (-a / b).clamp(-1.0, 1.0).acos()
    };
    let light = a * h0 + b * h0.sin();
    if light <= 1e-9 {
        return 0.0;
    }
    let square = a * a * h0 + 2.0 * a * b * h0.sin() + b * b * (h0 / 2.0 + (2.0 * h0).sin() / 4.0);
    square / light
}

/// The temperature at which the rain `cloud_rain_mm` sets the scale of the
/// cloud cover: the mean surface temperature of the Earth.
const CLOUD_RAIN_K: f64 = 288.15;

/// The asymmetry factor of the scattering of sunlight by cloud drops
/// (Hansen and Travis 1974).
const CLOUD_ASYMMETRY: f64 = 0.85;

/// The albedo of a cloud with the scaled optical depth `x = (1 − g) τ` at
/// the cosine `mu` of the zenith angle: the Eddington solution for a layer
/// that does not absorb (Shettle and Weinman 1970). A cloud reflects more
/// of a low sun.
pub fn cloud_reflectance(mu: f64, x: f64) -> f64 {
    let mu = mu.max(0.05);
    let tau = x / (1.0 - CLOUD_ASYMMETRY);
    (x + (2.0 / 3.0 - mu) * (1.0 - (-tau / mu).exp())) / (4.0 / 3.0 + x)
}

/// The reflectance of a cloud with the scaled optical depth `x` for
/// diffuse light, as the light that the surface reflects up to it: the
/// reflectance at each angle weighted by `2 μ dμ`.
pub fn diffuse_reflectance(x: f64) -> f64 {
    let n = 50;
    (0..n)
        .map(|k| {
            let mu = (k as f64 + 0.5) / n as f64;
            cloud_reflectance(mu, x) * 2.0 * mu / n as f64
        })
        .sum()
}

/// The clear air over a cell: its reflectance for the sunlight and for the
/// light from below, and the share of the light that it absorbs on the way
/// down and on the way up.
#[derive(Clone, Copy)]
pub struct Air {
    pub up: f64,
    pub down: f64,
    pub absorb_down: f64,
    pub absorb_up: f64,
}

/// The magnification of the path of the sunlight at the cosine `mu` of the
/// zenith angle, with the curvature of the Earth (Lacis and Hansen 1974).
fn magnification(mu: f64) -> f64 {
    35.0 / (1224.0 * mu * mu + 1.0).sqrt()
}

/// The path of diffuse light through a layer, as a multiple of the
/// vertical path (Lacis and Hansen 1974).
const DIFFUSE_PATH: f64 = 1.66;

/// The ozone of the column, in cm at standard pressure and temperature:
/// 300 Dobson units, the global mean of the Earth (London 1980).
const OZONE_CM: f64 = 0.3;

/// The reflectance of the aerosol in clear air: fitted to the clear-sky
/// albedo of ERA5, 2008 to 2010, with the rest of `clear_air`. It is near
/// the clear-sky direct effect of the aerosol of the Earth, about 6 W/m²
/// (Bellouin et al. 2005).
const AEROSOL_REFLECTANCE: f64 = 0.02;

/// The share of the sunlight that water vapor absorbs on the path of `y`
/// cm of water (Lacis and Hansen 1974, Eq. 17).
fn vapor_absorption(y: f64) -> f64 {
    2.9 * y / ((1.0 + 141.5 * y).powf(0.635) + 5.925 * y)
}

/// The share of the sunlight that ozone absorbs on the path of `x` cm of
/// ozone, in the visible and the ultraviolet (Lacis and Hansen 1974,
/// Eqs. 14 and 15).
fn ozone_absorption(x: f64) -> f64 {
    0.02118 * x / (1.0 + 0.042 * x + 0.000323 * x * x)
        + 1.082 * x / (1.0 + 138.6 * x).powf(0.805)
        + 0.0658 * x / (1.0 + (103.6 * x).powi(3))
}

/// The clear air at the cosine `mu` of the zenith angle over the column
/// water `water`, in kg/m²: the Rayleigh reflectance of Lacis and Hansen
/// (1974, Eqs. 18 and 19) with the reflectance of the aerosol, and the
/// absorption by water vapor and ozone on each path.
pub fn clear_air(mu: f64, water: f64) -> Air {
    let mu = mu.max(0.05);
    let cm = water.max(0.0) / 10.0;
    let m = magnification(mu);
    Air {
        up: 0.28 / (1.0 + 6.43 * mu) + AEROSOL_REFLECTANCE,
        down: 0.0685 + AEROSOL_REFLECTANCE,
        absorb_down: vapor_absorption(cm * m) + ozone_absorption(OZONE_CM * m),
        absorb_up: vapor_absorption(cm * DIFFUSE_PATH) + ozone_absorption(OZONE_CM * DIFFUSE_PATH),
    }
}

/// The albedo of the planet over a cell: the cloud cover `cloud` with the
/// reflectance `r` for the sunlight and `diffuse` for the light from below,
/// the clear air `air`, and the surface with `surface`. The light reflects
/// between the surface and the layer above it many times:
/// `r + t t* a / (1 − r* a)` (the adding method, Liou 2002, section 3.5).
/// The air absorbs on each pass. A cloud over snow adds less than over the
/// sea.
pub fn planetary_albedo(cloud: f64, r: f64, diffuse: f64, air: Air, surface: f64) -> f64 {
    let column = |up: f64, down: f64| {
        up + (1.0 - up - air.absorb_down).max(0.0) * (1.0 - down - air.absorb_up).max(0.0) * surface
            / (1.0 - down * surface)
    };
    let layer = |c: f64, a: f64| 1.0 - (1.0 - c) * (1.0 - a);
    cloud * column(layer(r, air.up), layer(diffuse, air.down))
        + (1.0 - cloud) * column(air.up, air.down)
}

/// The scaled optical depth of the clouds of the planet: the clouds
/// reflect `albedo` of the sunlight at the mean zenith angle of the light.
pub fn cloud_depth(p: &Planet, albedo: f64) -> f64 {
    let w = p.grid.areas();
    let (mut sum, mut light) = (0.0, 0.0);
    for m in 0..12 {
        for (i, wi) in w.iter().enumerate() {
            let q = p.insolation[m][i] * wi;
            sum += q * p.zenith[m][i];
            light += q;
        }
    }
    let mu = sum / light;
    let (mut lo, mut hi) = (1e-4, 100.0);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if cloud_reflectance(mu, mid) < albedo {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// The albedo of open water at the cosine `mu` of the zenith angle, after
/// Briegleb et al. (1986).
pub fn water_albedo(mu: f64) -> f64 {
    let mu = mu.max(0.05);
    0.026 / (mu.powf(1.7) + 0.065) + 0.15 * (mu - 0.1) * (mu - 0.5) * (mu - 1.0)
}

/// The monthly sea-level temperature of the energy balance, in K, and the
/// monthly albedo.
pub struct Temperature {
    /// The temperature of the surface: the mixed layer of a sea cell, and
    /// the ground of a land cell.
    pub sea_level_k: [Vec<f64>; 12],
    /// The temperature of the air of the balance.
    pub air_k: [Vec<f64>; 12],
    pub albedo: [Vec<f64>; 12],
}

/// The factored energy balance and the constant `A` of its longwave line
/// `A + B T`.
pub struct Balance {
    ebm: ebm::Ebm,
    a: f64,
    /// The surface exchange of each cell in the operator, in W/(m² K).
    exchange: Vec<f64>,
}

/// The surface exchange at the temperature `t` of the surface, in K, in
/// W/(m² K): the sensible heat, the latent heat of a surface that
/// evaporates at the potential rate (Penman 1948), and the longwave of the
/// surface, `ρ C_H |U| (c_p + L dq_s/dT) + 4 σ T³` (Garratt 1992, chapter
/// 3). It is the local exchange, with the air held fixed: the balance
/// carries the response of the air. Ground that dries out gets the dry
/// warming of the water stage.
pub fn surface_exchange(p: &Planet, t: f64) -> f64 {
    let s = &p.setup;
    let (_, slope) = crate::model::saturation(t, s.atmosphere.surface_pressure_pa);
    let sensible = s.params.ground_exchange;
    sensible * (1.0 + water::LATENT / s.params.cp * slope) + 4.0 * 5.670_374e-8 * t.powi(3)
}

impl Balance {
    /// The balance with the yearly share of sea ice `ice` of each cell and
    /// the mean surface exchange of each cell `exchange`, in W/(m² K).
    /// Ice parts the surface from the mixed layer, so an ice-covered sea
    /// has the heat capacity of the air and the ice (Wagner and Eisenman
    /// 2015).
    /// `depth` is the depth of the mixed layer of each sea cell, in m.
    /// `wind` is the yearly mean east wind, in m/s. It carries the heat of
    /// the air along the latitude circles (Seager et al. 2002). The heat
    /// that the mean meridional flow carries is in the diffusion.
    pub fn new(
        p: &Planet,
        tune: &Tune,
        ice: &[f64],
        exchange: &[f64],
        wind: Option<&[f64]>,
        depth: &[f64],
    ) -> Balance {
        let s = &p.setup;
        let cells = p.len();
        let reference = p.reference_k;
        let (olr, b) = s.olr(reference);
        let a = olr - b * reference;
        let rotation =
            ((s.params.omega0 / s.omega.abs()).powi(2)).min(s.params.max_rotation_factor);
        let d = tune.diffusion * (s.atmosphere.surface_pressure_pa / s.params.p0_pa) * rotation;
        let tropic = wind::hadley_edge(p, tune);
        let conductance: Vec<[f64; 4]> = (0..cells)
            .map(|i| {
                std::array::from_fn(|k| {
                    let e = &p.grid.edges(i)[k];
                    // Within the Hadley cells the mean circulation carries
                    // heat as well as the eddies, `hadley_mixing` times as
                    // much at 15° (Trenberth and Stepaniak 2003). Its
                    // transport falls to zero at the edge of the cell, where
                    // the eddies carry all of it (Held and Hou 1980).
                    let lat = 0.5 * (p.lat[i] + p.lat[e.neighbor as usize]);
                    let shape = |x: f64| {
                        if x.abs() < tropic {
                            (std::f64::consts::FRAC_PI_2 * x / tropic).cos().powi(2)
                        } else {
                            0.0
                        }
                    };
                    let f = 1.0 + tune.hadley_mixing * shape(lat) / shape(15f64.to_radians());
                    d * f * e.length / e.distance
                })
            })
            .collect();
        let air = vec![s.air_capacity; cells];
        let advection: Vec<[f64; 4]> = (0..cells)
            .map(|i| {
                let Some(east) = wind else {
                    return [0.0; 4];
                };
                let u = |j: usize| scale(p.east[j], east[j]);
                std::array::from_fn(|k| {
                    let e = &p.grid.edges(i)[k];
                    let j = e.neighbor as usize;
                    let un = dot(scale(add(u(i), u(j)), 0.5), e.normal);
                    if un < 0.0 {
                        -un * e.length / s.radius_m * air[i]
                    } else {
                        0.0
                    }
                })
            })
            .collect();
        let ground = s.params.land_capacity;
        let mixed: Vec<Option<f64>> = (0..cells)
            .map(|i| {
                Some(if s.land[i] {
                    ground
                } else {
                    {
                        let c = s.params.ocean_capacity * depth[i] / base_depth(p);
                        c + ice[i] * (ground - c)
                    }
                })
            })
            .collect();
        let exchange = exchange.to_vec();
        let omega = std::f64::consts::TAU / s.sky.period_s();
        let ebm = ebm::Ebm::new(
            &p.grid,
            &conductance,
            &conductance,
            &advection,
            &vec![b; cells],
            &ebm::Layers {
                air: &air,
                mixed: &mixed,
                exchange: &exchange,
            },
            omega,
        );
        Balance { ebm, a, exchange }
    }
}

/// The water that the root zone holds, in mm: the largest deficit of the
/// year, by the mass curve of the rain against the demand of the plants
/// (Gao et al. 2014; Wang-Erlandsson et al. 2016). The demand is the yearly
/// evaporation, spread over the months as the potential evaporation. The
/// root zone holds at least the bucket of Manabe (1969).
fn root_zone(p: &Planet, tune: &Tune, water: &[water::MonthWater], days: f64) -> Vec<f64> {
    (0..p.len())
        .map(|i| {
            if !p.setup.land[i] {
                return tune.soil_mm;
            }
            let e: f64 = water.iter().map(|w| w.evaporation[i]).sum::<f64>() / 12.0;
            let ep: f64 = water.iter().map(|w| w.potential[i]).sum::<f64>() / 12.0;
            if ep <= 0.0 {
                return tune.soil_mm;
            }
            let (mut deficit, mut largest) = (0.0f64, 0.0f64);
            for k in 0..24 {
                let m = k % 12;
                let demand = e * water[m].potential[i] / ep;
                deficit = (deficit + (demand - water[m].precipitation[i]) * days).max(0.0);
                if k >= 12 {
                    largest = largest.max(deficit);
                }
            }
            largest.max(tune.soil_mm)
        })
        .collect()
}

/// The albedo of land under plants: the forest of the Amazon (Culf et
/// al. 1995).
pub const PLANT_ALBEDO: f64 = 0.13;
/// The albedo of bare dry ground: the deserts of North Africa and Arabia
/// (Tsvetsinskaya et al. 2002).
pub const BARE_ALBEDO: f64 = 0.35;

/// The share of the cloud cover with low tops, as a mean over the Earth.
pub const LOW_SHARE: f64 = 0.60;

/// The infrared that the cloud cover `cloud` holds back at the ground
/// temperature `ts`, against the mean cloud of the line of the outgoing
/// infrared, in W/m².
pub fn held_longwave(s: &Setup, ts: f64, cloud: f64) -> f64 {
    let cre = |c: f64| s.cloudy_olr(ts, 0.0).0 - s.cloudy_olr(ts, c).0;
    cre(cloud) - cre(s.params.mean_cloud)
}

/// Solves the energy balance with the cloud cover `cloud` of each month and
/// the extra heat `heat` of each cell, in W/m², which the surface takes.
/// The sunlight warms the surface, and the yearly mean of the sunlight
/// passes on to the air: the surface exchange is linear about the state
/// where the surface gives up the sunlight that it takes in. The exchange
/// of land changes with the month, and `fix` carries the difference from
/// the exchange of the operator, in W/m², from one call to the next.
#[allow(clippy::too_many_arguments)]
pub fn temperature(
    p: &Planet,
    tune: &Tune,
    balance: &Balance,
    cloud: &[Vec<f64>; 12],
    heat: &[f64],
    fix: &mut [Vec<f64>; 12],
    melt: &mut [Vec<f64>; 12],
    stratified: &[f64],
    bare: &[f64],
    vapor: &[Vec<f64>; 12],
) -> Temperature {
    let s = &p.setup;
    let cells = p.len();
    let (ebm, a) = (&balance.ebm, balance.a);
    let reference = p.reference_k;
    let mut t: [Vec<f64>; 12] = std::array::from_fn(|_| vec![reference; cells]);
    let mut albedo: [Vec<f64>; 12] = std::array::from_fn(|_| vec![0.3; cells]);
    let mut air_k = t.clone();
    let depth = cloud_depth(p, tune.cloud_albedo);
    let diffuse = diffuse_reflectance(depth);
    let low_depth = cloud_depth(p, tune.low_cloud_albedo);
    let low_diffuse = diffuse_reflectance(low_depth);
    for round in 0..tune.albedo_rounds {
        let warmest: Vec<f64> = (0..cells)
            .map(|i| {
                let top = (0..12).map(|m| t[m][i]).fold(f64::MIN, f64::max);
                top - tune.surface_lapse * s.height_m[i] - 273.15
            })
            .collect();
        let perennial: Vec<f64> = (0..cells)
            .map(|i| stratified[i] * perennial_ice((0..12).map(|m| t[m][i]).sum::<f64>() / 12.0))
            .collect();
        let sun: [Vec<f64>; 12] = std::array::from_fn(|m| {
            (0..cells)
                .map(|i| {
                    let al =
                        surface_albedo(p, tune, m, i, t[m][i], warmest[i], perennial[i], bare[i]);
                    // The low and the high clouds each have their own depth.
                    let r = LOW_SHARE * cloud_reflectance(p.zenith[m][i], low_depth)
                        + (1.0 - LOW_SHARE) * cloud_reflectance(p.zenith[m][i], depth);
                    let rd = LOW_SHARE * low_diffuse + (1.0 - LOW_SHARE) * diffuse;
                    let air = clear_air(p.zenith[m][i], vapor[m][i]);
                    let al = planetary_albedo(cloud[m][i], r, rd, air, al);
                    let al = if round == 0 {
                        al
                    } else {
                        albedo[m][i] + tune.albedo_relax * (al - albedo[m][i])
                    };
                    albedo[m][i] = al;
                    // The clouds hold back the infrared of the surface, with
                    // black tops at the cloud height: the line of the outgoing
                    // infrared holds at the mean cloud, and each cell adds the
                    // difference of its own cloud (Ramanathan et al. 1989).
                    // The clouds hold back the infrared of the ground at its
                    // height.
                    let ground = t[m][i] - tune.surface_lapse * s.height_m[i];
                    let held = held_longwave(s, ground, cloud[m][i]);
                    p.insolation[m][i] * (1.0 - al) + held
                })
                .collect()
        });
        if round > 0 {
            for m in 0..12 {
                for i in 0..cells {
                    let g = surface_exchange(p, t[m][i] - tune.surface_lapse * s.height_m[i]);
                    let new = (g - balance.exchange[i]) * (t[m][i] - air_k[m][i]);
                    fix[m][i] += tune.albedo_relax * (new - fix[m][i]);
                }
            }
        }
        let (mean, harmonics) = ebm::analyze(&sun);
        let (fm, fh) = ebm::analyze(fix);
        // The lasting ice melts in summer at the melting point, and in winter
        // the water freezes onto its base and the heat of the freezing
        // reaches the surface through the ice. Over the year the two balance.
        let ice_heat: [Vec<f64>; 12] = std::array::from_fn(|m| {
            (0..cells)
                .map(|i| {
                    let total: f64 = melt.iter().map(|x| x[i]).sum();
                    let cold: f64 = (0..12).map(|k| (MELT_K - t[k][i]).max(0.0)).sum();
                    let back = if cold > 0.0 {
                        total * (MELT_K - t[m][i]).max(0.0) / cold
                    } else {
                        0.0
                    };
                    back - melt[m][i]
                })
                .collect()
        });
        let (im, ih) = ebm::analyze(&ice_heat);
        let fa: Vec<f64> = (0..cells).map(|i| mean[i] - a + fm[i]).collect();
        let fs: Vec<f64> = (0..cells).map(|i| heat[i] - fm[i] + im[i]).collect();
        let (am, sm) = ebm.solve_mean(&fa, &fs);
        let (ah, sh): (Vec<_>, Vec<_>) = harmonics
            .iter()
            .zip(&fh)
            .enumerate()
            .map(|(k, (h, f))| {
                let hs: Vec<(f64, f64)> = h
                    .iter()
                    .zip(f)
                    .zip(&ih[k])
                    .map(|((h, f), g)| (h.0 - f.0 + g.0, h.1 - f.1 + g.1))
                    .collect();
                ebm.solve_harmonic(k + 1, f, &hs)
            })
            .unzip();
        t = ebm::synthesize(&sm, &sh);
        air_k = ebm::synthesize(&am, &ah);
        // The melt that holds the lasting ice at the melting point.
        for i in 0..cells {
            let share = if s.land[i] {
                0.0
            } else {
                stratified[i] * perennial_ice((0..12).map(|m| t[m][i]).sum::<f64>() / 12.0)
            };
            for m in 0..12 {
                let step = share * balance.exchange[i] * (t[m][i] - MELT_K);
                melt[m][i] = (melt[m][i] + tune.albedo_relax * step).max(0.0);
                if share == 0.0 {
                    melt[m][i] = 0.0;
                }
            }
        }
    }
    Temperature {
        sea_level_k: t,
        air_k,
        albedo,
    }
}

/// The depth of the mixed layer of the planet's `ocean_capacity`, in m.
fn base_depth(p: &Planet) -> f64 {
    p.setup.params.ocean_capacity / (WATER_DENSITY * WATER_HEAT)
}

/// The density of sea water, in kg/m³.
const WATER_DENSITY: f64 = 1025.0;

/// The heat capacity of sea water, in J/(kg K).
const WATER_HEAT: f64 = 3990.0;

/// The drag coefficient of the sea surface at 10 m for winds of 4 to 11 m/s
/// (Large and Pond 1981).
const SEA_DRAG: f64 = 1.2e-3;

/// The share of the work of the wind that mixes the layer down (Niiler and
/// Kraus 1977, the factor m).
const WIND_MIXING: f64 = 0.4;

/// The thermal expansion of sea water of salinity 35 at the surface, in
/// 1/K, at the temperature `t`, in °C: a fit to the table of Gill (1982,
/// appendix 3).
fn expansion(t: f64) -> f64 {
    let t = t.clamp(-2.0, 32.0);
    (0.53 + 0.123 * t - 0.0011 * t * t) * 1e-4
}

/// The depth of the mixed layer of each sea cell, in m. In the months that
/// the sea gains heat, the layer is as deep as the work of the wind can mix
/// against the buoyancy of the heat: `h = 2 m u*³ / B`, with
/// `B = g α Q / (ρ c_p)` (Kraus and Turner 1967; Niiler and Kraus 1977).
/// `Q` is the mean excess of the sunlight at the surface over its yearly
/// mean in those months. In the seasonal cycle of the net heat flux of the
/// sea, the sunlight is the main part. `u*` is the friction velocity of the
/// mean speed of the surface wind with its eddies and gusts, from the eddy
/// diffusivity `k` of the last round. Cold water has a small expansion, so
/// a cold and windy sea mixes deep. The layer is no shallower than the
/// planet's mixed layer, which holds the winter mixing of the other seas.
fn mixed_depth(
    p: &Planet,
    tune: &Tune,
    t_sl: &[Vec<f64>; 12],
    albedo: &[Vec<f64>; 12],
    months: &[wind::Month],
    k: &[Vec<f64>; 12],
    ice: &[Vec<f64>; 12],
) -> Vec<f64> {
    let s = &p.setup;
    let floor = base_depth(p);
    (0..p.len())
        .map(|i| {
            if s.land[i] {
                return floor;
            }
            let sun: Vec<f64> = (0..12)
                .map(|m| tune.surface_share * p.insolation[m][i] * (1.0 - albedo[m][i]))
                .collect();
            let mean = sun.iter().sum::<f64>() / 12.0;
            let (mut q, mut u3, mut tw, mut n) = (0.0, 0.0, 0.0, 0.0);
            for m in 0..12 {
                if sun[m] > mean && ice[m][i] < 0.5 {
                    let speed =
                        water::surface_speed(tune, months[m].east[i], months[m].north[i], k[m][i]);
                    let u = (s.air_density * SEA_DRAG / WATER_DENSITY).sqrt() * speed;
                    q += sun[m] - mean;
                    u3 += u.powi(3);
                    tw += t_sl[m][i].max(SEA_FREEZE_K) - 273.15;
                    n += 1.0;
                }
            }
            if n == 0.0 || q <= 0.0 {
                return floor;
            }
            let b = s.gravity * expansion(tw / n) * (q / n) / (WATER_DENSITY * WATER_HEAT);
            (2.0 * WIND_MIXING * (u3 / n) / b).max(floor)
        })
        .collect()
}

/// The share of a sea cell under ice that lasts through the summer, from
/// its yearly mean surface temperature `t_year`, in K. Ice lasts where the
/// winter growth is more than the summer melt, about where the yearly mean
/// surface is below freezing (Thorndike 1992).
pub fn perennial_ice(t_year: f64) -> f64 {
    ((SEA_FREEZE_K + 1.0 - t_year) / 4.0).clamp(0.0, 1.0)
}

/// The sea ice of a month: the ice of the surface temperature `t`, and at
/// least the ice that lasts through the year.
fn sea_ice(t: f64, perennial: f64) -> f64 {
    ((SEA_FREEZE_K + 1.0 - t) / 4.0)
        .clamp(0.0, 1.0)
        .max(perennial)
}

/// The heat that the sea brings under the ice beyond that of a
/// stratified sea, in W/m², at which no ice lasts through the summer:
/// 4 kcal/(cm² yr) (Maykut and Untersteiner 1971).
const LASTING_FLUX: f64 = 5.3;

/// The melting point of ice, in K. The surface of the ice that lasts
/// through the summer stays at it (Maykut and Untersteiner 1971).
const MELT_K: f64 = 273.15;

/// The albedo of the bare surface of cell `i` at the sea-level temperature
/// `t`, in K, and the warmest monthly temperature at its height `warmest`,
/// in °C.
#[allow(clippy::too_many_arguments)]
fn surface_albedo(
    p: &Planet,
    tune: &Tune,
    m: usize,
    i: usize,
    t: f64,
    warmest: f64,
    perennial: f64,
    bare: f64,
) -> f64 {
    let s = &p.setup;
    let par = &s.params;
    if s.land[i] {
        let tc = t - tune.surface_lapse * s.height_m[i] - 273.15;
        if warmest < 0.0 {
            return tune.ice_sheet_albedo;
        }
        let snow = ((1.0 - tc) / 6.0).clamp(0.0, 1.0);
        // Plants cover the ground that is wet through the year, and dry
        // ground is bare.
        let open = PLANT_ALBEDO + bare * (BARE_ALBEDO - PLANT_ALBEDO);
        open + snow * (tune.land_snow_albedo - open)
    } else {
        let ice = sea_ice(t, perennial);
        let sea = water_albedo(p.zenith[m][i]);
        let frozen = par.albedo_under(par.albedo_ice, s.visible, 0.0);
        sea + ice * (frozen - sea)
    }
}

/// Computes the diagnostic climate of `world` on the grid with face size
/// `n`.
pub fn climate(world: &World, n: usize, params: Params, tune: &Tune) -> Climate {
    let mut times = Vec::new();
    let mut clock = Instant::now();
    let mut lap = |name: &'static str, times: &mut Vec<(&'static str, f64)>| {
        times.push((name, clock.elapsed().as_secs_f64()));
        clock = Instant::now();
    };
    let p = Planet::new(world, n, params);
    let s = &p.setup;
    let cells = p.len();
    let mut smoother = wind::Smoother::new(&p);
    let sea: Vec<f64> = s.land.iter().map(|&l| if l { 0.0 } else { 1.0 }).collect();
    let sea_share = smoother.smooth(&p, &sea, tune.sea_share_m);
    let friction = wind::friction(&p, tune, &mut smoother);
    let drag = wind::form_drag(&p, tune);
    let barrier = wind::barriers(&p, tune, &friction);
    // The 10 m wind of a land cell for the wind of the sea law.
    let land_ratio = wind::land_ratio(tune);
    let ten_m = |i: usize| if s.land[i] { land_ratio } else { 1.0 };
    lap("setup", &mut times);
    let mut cloud: [Vec<f64>; 12] = std::array::from_fn(|_| vec![s.params.mean_cloud; cells]);
    let mut heat = sea::overturning(&p, tune, &vec![0.0; cells]);
    let first: Vec<f64> = (0..cells)
        .map(|i| surface_exchange(&p, p.reference_k - tune.surface_lapse * s.height_m[i]))
        .collect();
    let mut depth = vec![base_depth(&p); cells];
    let mut eddy_k: Option<[Vec<f64>; 12]> = None;
    let mut balance = Balance::new(&p, tune, &vec![0.0; cells], &first, None, &depth);
    let mut fix: [Vec<f64>; 12] = std::array::from_fn(|_| vec![0.0; cells]);
    let mut melt: [Vec<f64>; 12] = std::array::from_fn(|_| vec![0.0; cells]);
    lap("balance", &mut times);
    let mut anomaly = vec![0.0; cells];
    let mut upwelling = vec![0.0; cells];
    let mut under_ice = vec![0.0; cells];
    // Ice lasts through the summer only where the sea brings up little heat
    // under it. A fresh surface layer holds the warm deep water down
    // (Aagaard et al. 1981). Where the sea upwells, the deep water reaches
    // the surface layer and the winter convection mixes its heat up, so
    // the ice melts each summer (Gordon 1981; Martinson 1990). The share
    // that lasts falls to zero at the heat `LASTING_FLUX`.
    let mut stratified = vec![1.0; cells];
    let mut ice_share = vec![0.0; cells];
    let days = s.sky.period_s() / 12.0 / 86_400.0;
    let mut out = None;
    let mut column: Option<[Vec<f64>; 12]> = None;
    // The factorizations of the water of each month precondition the
    // solves of the later rounds, and the store of the land carries.
    let mut factors: [Option<crate::sparse_lu::SparseLu>; 12] = Default::default();
    let mut carried: Option<water::Store> = None;
    let mut dry: [Vec<f64>; 12] = std::array::from_fn(|_| vec![0.0; cells]);
    // The dryness of the ground at the start, and the share of the soil
    // water that the ground lacks.
    let start_dry = 0.5;
    let mut dryness: [Vec<f64>; 12] = std::array::from_fn(|_| vec![start_dry; cells]);
    // The column water of the last round, in kg/m², for the absorption of
    // the sunlight.
    let mut vapor: [Vec<f64>; 12] = std::array::from_fn(|_| vec![25.0; cells]);
    // The air temperature and the humidity of the surface air of the last
    // round, for the moist convection of the wind step.
    let mut surface_t: [Vec<f64>; 12] = std::array::from_fn(|_| vec![f64::NAN; cells]);
    let mut surface_q: [Vec<f64>; 12] = std::array::from_fn(|_| vec![f64::NAN; cells]);
    let mut capacity = vec![tune.soil_mm; cells];
    for round in 0..tune.rounds {
        // The currents hold the mixed layer `current_keep` of their anomaly
        // above the air, with the heat that they bring.
        // The currents move heat and make none: the forcing balances in
        // each band of latitude, as the anomaly does.
        let moved: Vec<f64> = (0..cells)
            .map(|i| {
                if s.land[i] {
                    f64::NAN
                } else {
                    // Ice parts the surface from the currents below it.
                    balance.exchange[i] * tune.current_keep * anomaly[i] * (1.0 - ice_share[i])
                }
            })
            .collect();
        let band = sea::zonal_sea(&p, &moved);
        let forcing: Vec<f64> = (0..cells)
            .map(|i| {
                let c = if s.land[i] {
                    0.0
                } else {
                    moved[i] - band.at(p.lat[i])
                };
                heat[i] + upwelling[i] + under_ice[i] + c
            })
            .collect();
        let bare: Vec<f64> = (0..cells)
            .map(|i| ((0..12).map(|m| dryness[m][i]).sum::<f64>() / 12.0).clamp(0.0, 1.0))
            .collect();
        let temp = temperature(
            &p,
            tune,
            &balance,
            &cloud,
            &forcing,
            &mut fix,
            &mut melt,
            &stratified,
            &bare,
            &vapor,
        );
        lap("temperature", &mut times);
        let lasting: Vec<f64> = (0..cells)
            .map(|i| {
                let year = (0..12).map(|m| temp.sea_level_k[m][i]).sum::<f64>() / 12.0;
                if s.land[i] {
                    0.0
                } else {
                    stratified[i] * perennial_ice(year)
                }
            })
            .collect();
        let t_sl: [Vec<f64>; 12] = std::array::from_fn(|m| {
            (0..cells)
                .map(|i| temp.sea_level_k[m][i] + dry[m][i])
                .collect()
        });
        let t_year: Vec<f64> = (0..cells)
            .map(|i| (0..12).map(|m| t_sl[m][i]).sum::<f64>() / 12.0)
            .collect();
        let months: Vec<wind::Month> = (0..12)
            .map(|m| {
                wind::month(
                    &p,
                    tune,
                    &mut smoother,
                    &sea_share,
                    &friction,
                    &drag,
                    &barrier,
                    &t_sl[m],
                    &t_year,
                    &dryness[m],
                    &surface_t[m],
                    &surface_q[m],
                )
            })
            .collect();
        lap("wind", &mut times);
        let east: [Vec<f64>; 12] = std::array::from_fn(|m| months[m].east.clone());
        let north: [Vec<f64>; 12] = std::array::from_fn(|m| months[m].north.clone());
        let air: [Vec<f64>; 12] = std::array::from_fn(|m| {
            let t: Vec<f64> = (0..cells)
                .map(|i| t_sl[m][i] - tune.surface_lapse * s.height_m[i])
                .collect();
            air::air_masses(&p, tune, &t, &east[m], &north[m], &p.insolation[m])
        });
        lap("air masses", &mut times);
        let air_sl: [Vec<f64>; 12] = std::array::from_fn(|m| {
            (0..cells)
                .map(|i| air[m][i] + tune.surface_lapse * s.height_m[i])
                .collect()
        });
        let currents = sea::currents(&p, &air_sl, &east, &north);
        let mean = sea::mean_current(&currents);
        let keep = if round == 0 {
            0.0
        } else {
            1.0 - tune.round_relax
        };
        let blend = |old: &mut [f64], new: &[f64]| {
            for (o, n) in old.iter_mut().zip(new) {
                *o = keep * *o + (1.0 - keep) * n;
            }
        };
        blend(
            &mut anomaly,
            &sea::current_anomaly(&p, tune, &mean, &t_year),
        );
        let edges = [0, 1].map(|h| months.iter().map(|m| m.highs[h]).sum::<f64>() / 12.0);
        blend(
            &mut upwelling,
            &sea::upwelling_heat(&p, &currents, &t_year, edges),
        );
        // Under the ice, the upwelling brings deep water, which melts the ice
        // from below (Martinson 1990).
        // The deep water sinks from the open sea of winter, so it is no
        // colder than the freezing point, and the sea under the winter ice
        // does not count.
        let coldest: Vec<f64> = (0..cells)
            .map(|i| {
                (0..12)
                    .map(|m| t_sl[m][i].max(SEA_FREEZE_K))
                    .fold(f64::MAX, f64::min)
            })
            .collect();
        let winter_ice: Vec<f64> = (0..cells)
            .map(|i| {
                (0..12)
                    .map(|m| sea_ice(t_sl[m][i], lasting[i]))
                    .fold(0.0, f64::max)
            })
            .collect();
        let deep = sea::deep_water(&p, tune, &winter_ice, &coldest);
        if let Some(deep) = deep {
            for (i, v) in stratified.iter_mut().enumerate() {
                let w = (0..12).map(|m| currents.upwelling[m][i]).sum::<f64>() / 12.0;
                let flux = s.params.ocean_capacity * w.max(0.0) * (deep - SEA_FREEZE_K).max(0.0);
                *v = (1.0 - flux / LASTING_FLUX).clamp(0.0, 1.0);
            }
        }
        let new: Vec<f64> = (0..cells)
            .map(|i| {
                let Some(deep) = deep else { return 0.0 };
                if s.land[i] {
                    return 0.0;
                }
                let w = (0..12).map(|m| currents.upwelling[m][i]).sum::<f64>() / 12.0;
                let frozen = (0..12)
                    .map(|m| sea_ice(t_sl[m][i], lasting[i]))
                    .sum::<f64>()
                    / 12.0;
                s.params.ocean_capacity * w.max(0.0) * (deep - SEA_FREEZE_K).max(0.0) * frozen
            })
            .collect();
        blend(&mut under_ice, &new);
        lap("currents", &mut times);
        // The water, two years so that the soil and the snow carry.
        let ice: [Vec<f64>; 12] = std::array::from_fn(|m| {
            (0..cells)
                .map(|i| sea_ice(t_sl[m][i], lasting[i]))
                .collect()
        });
        if round + 1 < tune.rounds {
            let new: Vec<f64> = (0..cells)
                .map(|i| {
                    if s.land[i] {
                        0.0
                    } else {
                        (0..12).map(|m| ice[m][i]).sum::<f64>() / 12.0
                    }
                })
                .collect();
            blend(&mut ice_share, &new);
            // The operator takes the mean exchange of the month, and `fix`
            // carries the rest.
            let land: Vec<f64> = (0..cells)
                .map(|i| {
                    let h = tune.surface_lapse * s.height_m[i];
                    (0..12)
                        .map(|m| surface_exchange(&p, temp.sea_level_k[m][i] - h))
                        .sum::<f64>()
                        / 12.0
                })
                .collect();
            for m in 0..12 {
                for i in 0..cells {
                    let t = &temp;
                    fix[m][i] +=
                        (balance.exchange[i] - land[i]) * (t.sea_level_k[m][i] - t.air_k[m][i]);
                }
            }
            let east_year: Vec<f64> = (0..cells)
                .map(|i| months.iter().map(|m| m.east[i]).sum::<f64>() / 12.0)
                .collect();
            if let Some(k) = &eddy_k {
                let new = mixed_depth(&p, tune, &t_sl, &temp.albedo, &months, k, &ice);
                blend(&mut depth, &new);
            }
            balance = Balance::new(
                &p,
                tune,
                &ice_share,
                &land,
                Some(east_year.as_slice()),
                &depth,
            );
            heat = sea::overturning(&p, tune, &ice_share);
        }
        let absorbed: [Vec<f64>; 12] = std::array::from_fn(|m| {
            (0..cells)
                .map(|i| p.insolation[m][i] * (1.0 - temp.albedo[m][i]))
                .collect()
        });
        let high: [Vec<f64>; 12] = std::array::from_fn(|m| {
            let z = wind::zonal(&p, &months[m].pressure);
            (0..cells).map(|i| months[m].pressure[i] - z[i]).collect()
        });
        // The eddies grow on the gradient of the free troposphere, which
        // is smooth within the Rossby radius (Charney 1963).
        let free: [Vec<f64>; 12] = std::array::from_fn(|m| {
            wind::zonal_smooth(&p, &air_sl[m], wind::rossby_radius(&p, tune))
        });
        let growth: [Vec<f64>; 12] =
            std::array::from_fn(|m| water::growth_rates(&p, tune, &free[m]));
        let k: [Vec<f64>; 12] = std::array::from_fn(|m| water::diffusivity(&p, tune, &free[m]));
        eddy_k = Some(k.clone());
        // The temperature of the free troposphere varies little within
        // the Rossby radius (Charney 1963; Sobel and Bretherton 2000), and
        // it sets the saturation of the column.
        let rossby = wind::rossby_radius(&p, tune);
        // The free troposphere is above the subcloud layer, so it has no
        // part of the gap between the sea and the air over it.
        let column_t: [Vec<f64>; 12] = std::array::from_fn(|m| {
            let above: Vec<f64> = (0..cells)
                .map(|i| {
                    if s.land[i] {
                        return air_sl[m][i];
                    }
                    let speed = months[m].east[i].hypot(months[m].north[i]) / tune.surface_wind
                        + tune.gust_m_s;
                    air_sl[m][i] + (1.0 - ice[m][i]) * air::sea_air_gap(&p, speed)
                })
                .collect();
            let smooth = smoother.smooth(&p, &above, rossby);
            (0..cells)
                .map(|i| smooth[i] - tune.surface_lapse * s.height_m[i])
                .collect()
        });
        let passes = if carried.is_some() { 1 } else { 2 };
        let mut store = carried.take().unwrap_or_else(|| water::Store {
            soil: vec![tune.soil_mm * (1.0 - start_dry); cells],
            snow: vec![0.0; cells],
            runoff: vec![0.0; cells],
        });
        let mut result: Vec<water::MonthWater> = Vec::new();
        let mut stores: Vec<water::Store> = Vec::new();
        // The heat that goes into the ground of land over a month,
        // `G = 0.07 (T_{m+1} − T_{m−1})` MJ/(m² day) (Allen et al. 1998,
        // FAO-56, equation 43).
        let ground_heat: [Vec<f64>; 12] = std::array::from_fn(|m| {
            (0..cells)
                .map(|i| {
                    if s.land[i] && tune.ground_heat > 0.0 {
                        tune.ground_heat * 1e6 / 86_400.0
                            * (air[(m + 1) % 12][i] - air[(m + 11) % 12][i])
                    } else {
                        0.0
                    }
                })
                .collect()
        });
        for _ in 0..passes {
            result.clear();
            stores.clear();
            for m in 0..12 {
                let input = water::MonthInput {
                    t_air: &air[m],
                    t_column: &column_t[m],
                    sst: &t_sl[m],
                    ice: &ice[m],
                    t_exchange: &temp.air_k[m],
                    east: &east[m],
                    north: &north[m],
                    cross_east: &months[m].cross_east,
                    cross_north: &months[m].cross_north,
                    shallow_east: &months[m].shallow_east,
                    shallow_north: &months[m].shallow_north,
                    absorbed: &absorbed[m],
                    high: &high[m],
                    growth: &growth[m],
                    free_t: &free[m],
                    days,
                    capacity: &capacity,
                    ground_heat: &ground_heat[m],
                };
                let start = column.as_ref().map(|c| c[m].as_slice());
                let w = water::month(&p, tune, &input, &k[m], &mut store, start, &mut factors[m]);
                result.push(w);
                stores.push(store.clone());
            }
            column = Some(std::array::from_fn(|m| result[m].rain.clone()));
        }
        carried = Some(store.clone());
        capacity = root_zone(&p, tune, &result, days);
        lap("water", &mut times);
        for (d, w) in dry.iter_mut().zip(&result) {
            blend(d, &w.warming);
        }
        // A deep dry mixed layer needs ground that is dry through the
        // year (the aridity of Budyko 1974).
        let arid: Vec<f64> = (0..cells)
            .map(|i| (0..12).map(|m| result[m].dryness[i]).sum::<f64>() / 12.0)
            .collect();
        for d in dryness.iter_mut() {
            blend(d, &arid);
        }
        for (v, r) in vapor.iter_mut().zip(&result) {
            blend(v, &r.column);
        }
        for m in 0..12 {
            let q = result[m].surface_humidity.clone();
            if surface_q[m][0].is_nan() {
                surface_q[m] = q;
                surface_t[m] = air[m].clone();
            } else {
                blend(&mut surface_q[m], &q);
                blend(&mut surface_t[m], &air[m]);
            }
        }
        // The rain moves the clouds and keeps their global mean. The rain
        // of a cloudy sky scales with the water that condenses in it, which
        // follows the saturation humidity of the air (Betts and
        // Harshvardhan 1987): cold air is cloudy with little rain. The scale
        // `cloud_rain_mm` holds at 15 °C.
        let ps = s.atmosphere.surface_pressure_pa;
        let q_ref = crate::model::saturation(CLOUD_RAIN_K, ps).0;
        let raw: [Vec<f64>; 12] = std::array::from_fn(|m| {
            (0..cells)
                .map(|i| {
                    let held = crate::model::saturation(air[m][i], ps).0 / q_ref;
                    let x = result[m].precipitation[i] * days / (tune.cloud_rain_mm * held);
                    1.0 - (-x).exp()
                })
                .collect()
        });
        let areas = p.grid.areas();
        let total: f64 = areas.iter().sum();
        let new: [Vec<f64>; 12] = std::array::from_fn(|m| {
            let mean = (0..cells).map(|i| raw[m][i] * areas[i]).sum::<f64>() / total;
            (0..cells)
                .map(|i| {
                    (s.params.mean_cloud + tune.cloud_spread * (raw[m][i] - mean)).clamp(0.05, 0.95)
                })
                .collect()
        });
        for (c, n) in cloud.iter_mut().zip(&new) {
            blend(c, n);
        }
        out = Some((
            t_sl,
            months,
            air,
            currents,
            result,
            stores,
            cloud.clone(),
            ice,
        ));
    }
    let (t_sl, months, air, currents, water, stores, cloud, ice) = out.expect("one round");
    let mut fields = Vec::new();
    let mut field = |o: Output, f: &dyn Fn(usize, usize) -> f64| {
        let mut field = Field::new(n);
        for m in 0..12 {
            field.months[m] = (0..cells).map(|i| f(m, i) as f32).collect();
            field.filled[m] = true;
        }
        field.update_year();
        fields.push((o, field));
    };
    field(Output::Temperature, &|m, i| air[m][i] - 273.15);
    field(Output::SeaSurfaceTemperature, &|m, i| {
        if s.land[i] {
            0.0
        } else {
            (t_sl[m][i] - 273.15).max(SEA_FREEZE_K - 273.15)
        }
    });
    field(Output::Pressure, &|m, i| months[m].pressure[i]);
    field(Output::WindEast, &|m, i| months[m].east[i] * ten_m(i));
    field(Output::WindNorth, &|m, i| months[m].north[i] * ten_m(i));
    field(Output::CurrentEast, &|m, i| {
        dot(currents.current[m][i], p.east[i])
    });
    field(Output::CurrentNorth, &|m, i| {
        dot(currents.current[m][i], p.north[i])
    });
    field(Output::Precipitation, &|m, i| water[m].precipitation[i]);
    field(Output::Snowfall, &|m, i| water[m].snowfall[i]);
    field(Output::Humidity, &|m, i| {
        1000.0 * water[m].surface_humidity[i]
    });
    field(Output::CloudCover, &|m, i| cloud[m][i]);
    field(Output::IceCover, &|m, i| {
        if s.land[i] { 0.0 } else { ice[m][i] }
    });
    field(Output::SoilWater, &|m, i| {
        if s.land[i] { stores[m].soil[i] } else { 0.0 }
    });
    field(Output::Runoff, &|m, i| {
        if s.land[i] { stores[m].runoff[i] } else { 0.0 }
    });
    let unsettled = (0..12).filter(|&m| !water[m].settled).collect();
    Climate {
        n,
        fields,
        times,
        unsettled,
    }
}

/// The longest solar day of a planet that the diagnostic climate applies
/// to, in s: 10 Earth days.
const MAX_SOLAR_DAY_S: f64 = 10.0 * 86_400.0;

/// True if the diagnostic climate applies to `planet`. The stages take the
/// mean light of a day in each month, so a month must hold at least three
/// solar days, and a solar day is at most 10 Earth days. The heat that the
/// air carries grows as `(Ω₀/Ω)²` up to `max_rotation_factor`, and the
/// Hadley cells, the Rossby radius, and the wind need the force of a fast
/// rotation. So the turn of the planet must not be slower than at that
/// factor. A tidally locked planet, a planet in a 3:2 resonance, and a slow
/// rotator keep only the run of the model.
pub fn applies(planet: &isotherm_world::Planet, params: &Params) -> bool {
    let solar = planet.solar_day_s();
    let month = planet.orbital_period_s() / 12.0;
    let omega = std::f64::consts::TAU / planet.rotation.sidereal_day_s.abs();
    !planet.is_locked()
        && solar <= MAX_SOLAR_DAY_S
        && 3.0 * solar <= month
        && (params.omega0 / omega).powi(2) <= params.max_rotation_factor
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_climate_applies_to_a_fast_rotator_only() {
        let params = Params::earth();
        let earth = isotherm_world::Planet::earth();
        assert!(applies(&earth, &params));
        let mut locked = earth.clone();
        locked.lock();
        assert!(!applies(&locked, &params));
        let mut resonance = earth.clone();
        resonance.rotation.sidereal_day_s = earth.orbital_period_s() * 2.0 / 3.0;
        assert!(!applies(&resonance, &params));
        let mut slow = earth.clone();
        slow.set_solar_day_s(100.0 * 86_400.0);
        assert!(!applies(&slow, &params));
        let mut backward = earth.clone();
        backward.rotation.sidereal_day_s = -20.0 * 86_400.0;
        assert!(!applies(&backward, &params));
        let mut fast = earth.clone();
        fast.set_solar_day_s(5.0 * 86_400.0);
        assert!(applies(&fast, &params));
    }
}
