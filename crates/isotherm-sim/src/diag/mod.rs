//! The diagnostic climate: the twelve monthly means of a planet, with no
//! time steps. Each stage answers one question from the results of the
//! stages before it: the temperature, the air masses, the pressure and the
//! wind, the currents, and the water. `docs/isotherm/SCIENCE.md` gives the
//! equations and their sources.

pub mod air;
pub mod ebm;
pub mod obs;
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
    /// The share of the diffusion between two land cells.
    pub land_diffusion: f64,
    /// The share of the diffusion that acts on the seasons.
    pub seasonal_diffusion: f64,
    /// The share of the heat capacity of the air in the heat capacity of
    /// land.
    pub land_air_share: f64,
    /// The albedo of a high and of a low cloud at the mean zenith angle of
    /// the light. They give Earth the planetary albedo of 0.291 (Loeb et
    /// al. 2018).
    pub cloud_albedo: f64,
    pub low_cloud_albedo: f64,
    /// The temperature of the tops of high clouds, in K.
    pub cloud_top_k: f64,
    /// The share of the light that the clear air reflects.
    pub air_reflectance: f64,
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
    /// The share of the yearly contrast in the contrast that sets the
    /// depth of a subpolar low, and the power of that contrast in the
    /// depth. The depth grows less than in proportion to the contrast. With
    /// observed temperatures, the values put the zonal trough of the south
    /// at 65 to 70° S, 29 to 31 hPa below the highs, as in ERA5.
    pub low_year_share: f64,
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
    /// The ratio of the wind that carries the water to the surface wind
    /// of the friction layer.
    pub moisture_wind: f64,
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
    /// The relative humidity of the air at the surface of the sea.
    pub surface_humidity: f64,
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
    /// The share of the warming of dry ground that the air takes.
    pub dry_warming: f64,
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
            seasonal_diffusion: 1.0,
            land_diffusion: 1.0,
            land_air_share: 1.0,
            cloud_albedo: 0.3325,
            low_cloud_albedo: 0.3375,
            cloud_top_k: 0.0,
            air_reflectance: 0.06,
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
            low_year_share: 1.0,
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
            moisture_wind: 1.0,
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
            surface_humidity: 0.8,
            gust_m_s: 3.0,
            surface_share: 0.665,
            net_longwave: 0.16,
            soil_mm: 150.0,
            melt_mm_per_k_day: 4.0,
            water_newton: 30,
            water_corrections: 12,
            water_tolerance: 0.05,
            cloud_spread: 0.6,
            dry_warming: 1.0,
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
    low_year_share,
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
    moisture_wind,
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
    surface_humidity,
    gust_m_s,
    surface_share,
    net_longwave,
    soil_mm,
    melt_mm_per_k_day,
    water_newton,
    water_corrections,
    water_tolerance,
    cloud_spread,
    dry_warming,
    surface_lapse,
    cloud_rain_mm,
    seasonal_diffusion,
    land_diffusion,
    land_air_share,
    cloud_albedo,
    low_cloud_albedo,
    cloud_top_k,
    air_reflectance,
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

/// The factored energy balance and its longwave line `A + B T`.
pub struct Balance {
    ebm: ebm::Ebm,
    a: f64,
    b: f64,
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
                    let land = s.land[i] && s.land[e.neighbor as usize];
                    let mut f = if land { tune.land_diffusion } else { 1.0 };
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
                    f *= 1.0 + tune.hadley_mixing * shape(lat) / shape(15f64.to_radians());
                    d * f * e.length / e.distance
                })
            })
            .collect();
        let seasonal: Vec<[f64; 4]> = conductance
            .iter()
            .map(|c| c.map(|v| v * tune.seasonal_diffusion))
            .collect();
        let air: Vec<f64> = (0..cells)
            .map(|i| {
                if s.land[i] {
                    tune.land_air_share * s.air_capacity
                } else {
                    s.air_capacity
                }
            })
            .collect();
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
            &seasonal,
            &advection,
            &vec![b; cells],
            &ebm::Layers {
                air: &air,
                mixed: &mixed,
                exchange: &exchange,
            },
            omega,
        );
        Balance {
            ebm,
            a,
            b,
            exchange,
        }
    }
}

/// The water that the root zone holds, in mm: the largest deficit of the
/// year, by the mass curve of the rain against the demand of the plants
/// (Gao et al. 2014; Wang-Erlandsson et al. 2016). The demand is the yearly
/// evaporation, spread over the months as the potential evaporation. The
/// root zone holds at least the bucket of Manabe (1969).
fn root_zone(
    p: &Planet,
    tune: &Tune,
    water: &[water::MonthWater],
    soil_rain: Option<&[Vec<f64>; 12]>,
    days: f64,
) -> Vec<f64> {
    (0..p.len())
        .map(|i| {
            if !p.setup.land[i] {
                return tune.soil_mm;
            }
            let rain = |m: usize| match soil_rain {
                Some(o) if o[m][i].is_finite() => o[m][i],
                _ => water[m].precipitation[i],
            };
            let e: f64 = water.iter().map(|w| w.evaporation[i]).sum::<f64>() / 12.0;
            let ep: f64 = water.iter().map(|w| w.potential[i]).sum::<f64>() / 12.0;
            if ep <= 0.0 {
                return tune.soil_mm;
            }
            let (mut deficit, mut largest) = (0.0f64, 0.0f64);
            for k in 0..24 {
                let m = k % 12;
                let demand = e * water[m].potential[i] / ep;
                deficit = (deficit + (demand - rain(m)) * days).max(0.0);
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
/// The height of the tops of low clouds above the surface, in m.
pub const LOW_TOP_M: f64 = 1000.0;

/// The infrared that the cloud cover `cloud` holds back at the ground
/// temperature `ts`, against the mean cloud of the line of the outgoing
/// infrared, in W/m². The share `low` of the cloud has its top at
/// `LOW_TOP_M`, and the rest at the temperature `top_k`, or at the low top
/// where the ground is colder. A cloud holds back the difference of the
/// emission at the ground and at its top.
pub fn held_longwave(s: &Setup, ts: f64, cloud: f64, low: f64, top_k: f64) -> f64 {
    let cre = |c: f64| s.cloudy_olr(ts, 0.0).0 - s.cloudy_olr(ts, c).0;
    let e = |t: f64| ts.powi(4) - t.max(1.0).powi(4);
    let low_k = ts - s.lapse * LOW_TOP_M;
    let mean = e(ts - s.lapse * s.params.cloud_top_m);
    let factor = if top_k > 0.0 && mean > 0.0 {
        ((1.0 - low) * e(top_k.min(low_k)) + low * e(low_k)) / mean
    } else {
        1.0
    };
    cre(cloud) * factor - cre(s.params.mean_cloud)
}

/// Solves the energy balance with the cloud cover `cloud` of each month and
/// the extra heat `heat` of each cell, in W/m², which the surface takes.
/// The sunlight warms the surface, and the yearly mean of the sunlight
/// passes on to the air: the surface exchange is linear about the state
/// where the surface gives up the sunlight that it takes in. The exchange
/// of land changes with the month, and `fix` carries the difference from
/// the exchange of the operator, in W/m², from one call to the next.
pub fn temperature(
    p: &Planet,
    tune: &Tune,
    balance: &Balance,
    cloud: &[Vec<f64>; 12],
    low: &[Vec<f64>; 12],
    heat: &[f64],
    fix: &mut [Vec<f64>; 12],
    melt: &mut [Vec<f64>; 12],
    stratified: &[f64],
    bare: &[f64],
    vapor: &[Vec<f64>; 12],
) -> Temperature {
    let s = &p.setup;
    let cells = p.len();
    let (ebm, a, b) = (&balance.ebm, balance.a, balance.b);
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
                    let lo = low[m][i];
                    let r = lo * cloud_reflectance(p.zenith[m][i], low_depth)
                        + (1.0 - lo) * cloud_reflectance(p.zenith[m][i], depth);
                    let rd = lo * low_diffuse + (1.0 - lo) * diffuse;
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
                    let held = held_longwave(s, ground, cloud[m][i], low[m][i], tune.cloud_top_k);
                    p.insolation[m][i] * (1.0 - al) + held
                })
                .collect()
        });
        if let (Ok(path), true) = (std::env::var("DIAG_CDUMP"), round + 1 == tune.albedo_rounds) {
            use std::fmt::Write as _;
            let mut out = String::from("m\tcell\tins\talbedo\tclear\tlw\tcloud\tolrc\n");
            for m in 0..12 {
                for i in 0..cells {
                    let al =
                        surface_albedo(p, tune, m, i, t[m][i], warmest[i], perennial[i], bare[i]);
                    let clear = planetary_albedo(
                        0.0,
                        0.0,
                        diffuse,
                        clear_air(p.zenith[m][i], vapor[m][i]),
                        al,
                    );
                    let g = t[m][i] - tune.surface_lapse * s.height_m[i];
                    let lw = held_longwave(s, g, cloud[m][i], low[m][i], tune.cloud_top_k)
                        + s.cloudy_olr(g, 0.0).0
                        - s.cloudy_olr(g, s.params.mean_cloud).0;
                    let _ = writeln!(
                        out,
                        "{m}\t{i}\t{:.2}\t{:.4}\t{:.4}\t{:.2}\t{:.3}\t{:.2}",
                        p.insolation[m][i],
                        albedo[m][i],
                        clear,
                        lw,
                        cloud[m][i],
                        a + b * air_k[m][i] + s.cloudy_olr(t[m][i], 0.0).0
                            - s.cloudy_olr(t[m][i], s.params.mean_cloud).0
                    );
                }
            }
            std::fs::write(path, out).unwrap();
        }
        if std::env::var("DIAG_ALB").is_ok() && round + 1 == tune.albedo_rounds {
            // By band: the cloud cover, the cloud reflectance, and the clear
            // albedo, weighted by the sunlight.
            let w = p.grid.areas();
            let mut line = String::new();
            for b in -8..8 {
                let (mut sf, mut sr, mut sc, mut si) = (0.0, 0.0, 0.0, 0.0);
                for i in 0..cells {
                    let lat = p.lat[i].to_degrees();
                    if lat < b as f64 * 10.0 || lat >= (b + 1) as f64 * 10.0 {
                        continue;
                    }
                    for m in 0..12 {
                        let q = p.insolation[m][i] * w[i];
                        let al = surface_albedo(
                            p,
                            tune,
                            m,
                            i,
                            t[m][i],
                            warmest[i],
                            perennial[i],
                            bare[i],
                        );
                        sf += q * cloud[m][i];
                        sr += q * cloud[m][i] * cloud_reflectance(p.zenith[m][i], depth);
                        sc += q * (1.0 - (1.0 - tune.air_reflectance) * (1.0 - al));
                        si += q;
                    }
                }
                line += &format!(" {}:{:.2}/{:.2}/{:.2}", b * 10, sf / si, sr / sf, sc / si);
            }
            eprintln!("cloud/refl/clear{line}");
            for b in [-7, 5, 6, 7] {
                let mut line = String::new();
                for m in 0..12 {
                    let (mut sc, mut sa, mut si) = (0.0, 0.0, 0.0);
                    for i in 0..cells {
                        let lat = p.lat[i].to_degrees();
                        if lat < b as f64 * 10.0 || lat >= (b + 1) as f64 * 10.0 {
                            continue;
                        }
                        let q = p.insolation[m][i] * w[i];
                        let al = surface_albedo(
                            p,
                            tune,
                            m,
                            i,
                            t[m][i],
                            warmest[i],
                            perennial[i],
                            bare[i],
                        );
                        sc += q * (1.0 - (1.0 - tune.air_reflectance) * (1.0 - al));
                        sa += q * albedo[m][i];
                        si += q;
                    }
                    line += &format!(" {:.2}/{:.2}", sc / si.max(1e-9), sa / si.max(1e-9));
                }
                eprintln!("month clear/all {}:{line}", b * 10);
            }
        }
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
        let tm = &sm;
        if std::env::var("DIAG_DEBUG").is_ok() {
            let w = p.grid.areas();
            let tot: f64 = w.iter().sum();
            let gm = |v: &[f64]| v.iter().zip(w).map(|(a, b)| a * b).sum::<f64>() / tot;
            eprintln!(
                "ebm a {a:.1} b {b:.2} ref {reference:.1} mean T {:.2} albedo {:.3} insol {:.1}",
                gm(tm),
                gm(&albedo[0]),
                gm(&p.insolation[0])
            );
            let mut z = [(0.0, 0.0); 9];
            for i in 0..cells {
                let b = (((p.lat[i].to_degrees() + 90.0) / 20.0) as usize).min(8);
                z[b].0 += tm[i] * w[i];
                z[b].1 += w[i];
            }
            eprintln!(
                "zonal {:?}",
                z.iter()
                    .map(|(a, b)| ((a / b - 273.15) * 10.0).round() / 10.0)
                    .collect::<Vec<_>>()
            );
            let k = p.grid.cell_of(crate::grid::normalize([
                25f64.to_radians().cos() * 10f64.to_radians().cos(),
                25f64.to_radians().cos() * 10f64.to_radians().sin(),
                25f64.to_radians().sin(),
            ]));
            eprintln!(
                "cell lat {:.1} lon {:.1} land {} h {:.0}",
                p.lat[k].to_degrees(),
                p.grid.lat_lon(k).1.to_degrees(),
                s.land[k],
                s.height_m[k]
            );
            for m in [0, 3, 6, 9] {
                eprintln!(
                    "  m{m} S {:.0} al {:.2} T {:.1}",
                    p.insolation[m][k],
                    albedo[m][k],
                    t[m][k] - 273.15
                );
            }
            let pa: f64 = (0..cells)
                .map(|i| albedo[0][i] * p.insolation[0][i] * w[i])
                .sum::<f64>()
                / (0..cells).map(|i| p.insolation[0][i] * w[i]).sum::<f64>();
            eprintln!(
                "planetary {pa:.3} sea {:.3} ice {:.3} land0 {:?}",
                s.albedo_sea,
                s.albedo_ice,
                s.land_albedo
                    .iter()
                    .zip(&s.land)
                    .find(|x| *x.1)
                    .map(|x| x.0)
            );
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
        let open = if std::env::var("DIAG_FLATLAND").is_ok() {
            par.albedo_under(par.albedo_land, s.visible, 0.0)
        } else {
            PLANT_ALBEDO + bare * (BARE_ALBEDO - PLANT_ALBEDO)
        };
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
    let drag = if std::env::var("DIAG_NOTOFD").is_ok() {
        vec![0.0; cells]
    } else {
        wind::form_drag(&p, tune)
    };
    let barrier = wind::barriers(&p, tune, &friction);
    // The 10 m wind of a land cell for the wind of the sea law.
    let land_ratio = if std::env::var("DIAG_NOLR").is_ok() {
        1.0
    } else {
        wind::land_ratio(tune)
    };
    let ten_m = |i: usize| if s.land[i] { land_ratio } else { 1.0 };
    if std::env::var("DIAG_TOFD").is_ok() {
        let mut v: Vec<f64> = (0..cells).filter(|&i| s.land[i]).map(|i| drag[i]).collect();
        v.sort_by(f64::total_cmp);
        let q = |x: f64| v[((v.len() - 1) as f64 * x) as usize];
        eprintln!(
            "tofd texel {:.0} m ratio {:.3} C q10 {:.4} q50 {:.4} q90 {:.4} q99 {:.4}",
            s.texel_m,
            land_ratio,
            q(0.1),
            q(0.5),
            q(0.9),
            q(0.99)
        );
    }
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
    let start_dry: f64 = std::env::var("DIAG_START_DRY")
        .map(|v| v.parse().unwrap())
        .unwrap_or(0.5);
    let mut dryness: [Vec<f64>; 12] = std::array::from_fn(|_| vec![start_dry; cells]);
    let mut low_dryness = dryness.clone();
    // The column water of the last round, in kg/m², for the absorption of
    // the sunlight.
    let mut vapor: [Vec<f64>; 12] = std::array::from_fn(|_| vec![25.0; cells]);
    // The air temperature and the humidity of the surface air of the last
    // round, for the moist convection of the wind step.
    let mut surface_t: [Vec<f64>; 12] = std::array::from_fn(|_| vec![f64::NAN; cells]);
    let mut surface_q: [Vec<f64>; 12] = std::array::from_fn(|_| vec![f64::NAN; cells]);
    let load = |name: &str, file: &str| obs::wanted(name).then(|| obs::field(file, cells));
    let obs_t = load("t", "temperature");
    let obs_t_sea = obs_t
        .is_some()
        .then(|| obs::field("sea_surface_temperature", cells));
    let obs_cloud = load("cloud", "cloud_cover");
    let obs_low = load("lowcloud", "low_cloud");
    let mut low: [Vec<f64>; 12] = std::array::from_fn(|_| vec![LOW_SHARE; cells]);
    let obs_sst = load("sst", "sea_surface_temperature");
    let obs_p = load("p", "pressure");
    let obs_east = load("wind", "wind_east");
    let obs_north = load("wind", "wind_north");
    let obs_soil = load("soil", "precipitation");
    let obs_q = load("q", "dew_point");
    let pick = |o: &Option<[Vec<f64>; 12]>, m: usize, i: usize, model: f64, add: f64| match o {
        Some(o) if o[m][i].is_finite() => o[m][i] + add,
        _ => model,
    };
    let mut capacity = vec![tune.soil_mm; cells];
    let rounds: usize = std::env::var("DIAG_ROUNDS")
        .map(|v| v.parse().unwrap())
        .unwrap_or(tune.rounds);
    for round in 0..rounds {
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
        let half = sea::hemisphere_sea(&p, &moved);
        let gyre = std::env::var("DIAG_GYRE").is_ok();
        let forcing: Vec<f64> = (0..cells)
            .map(|i| {
                let c = if s.land[i] {
                    0.0
                } else {
                    if gyre {
                        moved[i] - half[usize::from(p.lat[i] < 0.0)]
                    } else {
                        moved[i] - band.at(p.lat[i])
                    }
                };
                heat[i] + upwelling[i] + under_ice[i] + c
            })
            .collect();
        if std::env::var("DIAG_TERMS").is_ok() {
            let w = p.grid.areas();
            let tot: f64 = w.iter().sum();
            let gm = |v: &dyn Fn(usize) -> f64| (0..cells).map(|i| v(i) * w[i]).sum::<f64>() / tot;
            let gs = |v: &dyn Fn(usize) -> f64| {
                let mut a = 0.0;
                let mut n = 0.0;
                for i in 0..cells {
                    if !s.land[i] {
                        a += v(i) * w[i];
                        n += w[i];
                    }
                }
                a / n
            };
            eprintln!(
                "terms round {round}: heat {:.2} upwell {:.2} current {:.2} (sea {:.2} {:.2} {:.2}) cloud {:.3}",
                gm(&|i| heat[i]),
                gm(&|i| upwelling[i]),
                gm(&|i| forcing[i] - heat[i] - upwelling[i]),
                gs(&|i| heat[i]),
                gs(&|i| upwelling[i]),
                gs(&|i| forcing[i] - heat[i] - upwelling[i]),
                gm(&|i| (0..12).map(|m| cloud[m][i]).sum::<f64>() / 12.0)
            );
        }
        if std::env::var("DIAG_ZTERMS").is_ok() && round + 1 == tune.rounds {
            let mut line = String::new();
            for b in -7..7 {
                let (mut h, mut u, mut c, mut n) = (0.0, 0.0, 0.0, 0.0);
                for i in 0..cells {
                    let lat = p.lat[i].to_degrees();
                    if s.land[i] || lat < b as f64 * 10.0 || lat >= (b + 1) as f64 * 10.0 {
                        continue;
                    }
                    let w = p.grid.area(i);
                    h += heat[i] * w;
                    u += upwelling[i] * w;
                    c += (forcing[i] - heat[i] - upwelling[i]) * w;
                    n += w;
                }
                line += &format!(" {}:{:.0}/{:.0}/{:.0}", b * 10, h / n, u / n, c / n);
            }
            eprintln!("sea heat/upwell/current{line}");
        }
        if obs_cloud.is_some() {
            for (m, c) in cloud.iter_mut().enumerate() {
                for (i, v) in c.iter_mut().enumerate() {
                    *v = pick(&obs_cloud, m, i, *v, 0.0);
                }
            }
        }
        if let Some(o) = &obs_low {
            for m in 0..12 {
                for i in 0..cells {
                    if o[m][i].is_finite() {
                        low[m][i] = (o[m][i] / cloud[m][i].max(0.05)).clamp(0.0, 1.0);
                    }
                }
            }
        }
        if std::env::var("DIAG_TERMS").is_ok() {
            let w = p.grid.areas();
            let tot: f64 = w.iter().sum();
            let gm = |v: &dyn Fn(usize) -> f64| (0..cells).map(|i| v(i) * w[i]).sum::<f64>() / tot;
            eprintln!(
                "terms round {round}: currents {:.2} upwell {:.2} cloud {:.3}",
                gm(&|i| forcing[i] - heat[i] - upwelling[i]),
                gm(&|i| upwelling[i]),
                gm(&|i| (0..12).map(|m| cloud[m][i]).sum::<f64>() / 12.0)
            );
        }
        let bare: Vec<f64> = (0..cells)
            .map(|i| ((0..12).map(|m| dryness[m][i]).sum::<f64>() / 12.0).clamp(0.0, 1.0))
            .collect();
        let temp = temperature(
            &p,
            tune,
            &balance,
            &cloud,
            &low,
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
                .map(|i| {
                    let model = temp.sea_level_k[m][i] + dry[m][i];
                    // Over open water the temperature of the energy balance
                    // is the temperature of the sea.
                    if !s.land[i] {
                        if let Some(o) = &obs_t_sea {
                            if o[m][i].is_finite() {
                                return o[m][i] + 273.15;
                            }
                        }
                    }
                    pick(
                        &obs_t,
                        m,
                        i,
                        model,
                        273.15 + tune.surface_lapse * s.height_m[i],
                    )
                })
                .collect()
        });
        let t_year: Vec<f64> = (0..cells)
            .map(|i| (0..12).map(|m| t_sl[m][i]).sum::<f64>() / 12.0)
            .collect();
        let mut months: Vec<wind::Month> = (0..12)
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
                    &low_dryness[m],
                    &surface_t[m],
                    &surface_q[m],
                )
            })
            .collect();
        for (m, month) in months.iter_mut().enumerate() {
            if obs_p.is_some() {
                for i in 0..cells {
                    month.pressure[i] = pick(&obs_p, m, i, month.pressure[i], 0.0);
                }
                let mean = s.atmosphere.surface_pressure_pa / 100.0;
                let anomaly: Vec<f64> = month.pressure.iter().map(|v| v - mean).collect();
                let r = wind::drag_friction(&p, tune, &anomaly, &friction, &drag);
                let (e, n, ce, cn) = wind::winds(&p, tune, &anomaly, &r, &barrier);
                (month.east, month.north, month.cross_east, month.cross_north) = (e, n, ce, cn);
            }
            for i in 0..cells {
                month.east[i] = pick(&obs_east, m, i, month.east[i] * ten_m(i), 0.0) / ten_m(i);
                month.north[i] = pick(&obs_north, m, i, month.north[i] * ten_m(i), 0.0) / ten_m(i);
            }
        }
        lap("wind", &mut times);
        let east: [Vec<f64>; 12] = std::array::from_fn(|m| months[m].east.clone());
        let north: [Vec<f64>; 12] = std::array::from_fn(|m| months[m].north.clone());
        let air: [Vec<f64>; 12] = std::array::from_fn(|m| {
            let t: Vec<f64> = (0..cells)
                .map(|i| t_sl[m][i] - tune.surface_lapse * s.height_m[i])
                .collect();
            let a = if std::env::var("DIAG_NOAIR").is_ok() {
                t.clone()
            } else {
                air::air_masses(&p, tune, &t, &east[m], &north[m], &p.insolation[m])
            };
            (0..cells)
                .map(|i| pick(&obs_t, m, i, a[i], 273.15))
                .collect()
        });
        let exchange_in: [Vec<f64>; 12] = std::array::from_fn(|m| {
            (0..cells)
                .map(|i| {
                    pick(
                        &obs_t,
                        m,
                        i,
                        temp.air_k[m][i],
                        273.15 + tune.surface_lapse * s.height_m[i],
                    )
                })
                .collect()
        });
        let sst_in: [Vec<f64>; 12] = std::array::from_fn(|m| {
            (0..cells)
                .map(|i| pick(&obs_sst, m, i, t_sl[m][i], 273.15))
                .collect()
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
        let deep = if std::env::var("DIAG_OLDDEEP").is_ok() {
            let c: Vec<f64> = (0..cells)
                .map(|i| (0..12).map(|m| t_sl[m][i]).fold(f64::MAX, f64::min))
                .collect();
            sea::deep_water(&p, tune, &ice_share, &c)
        } else {
            sea::deep_water(&p, tune, &winter_ice, &coldest)
        };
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
        if std::env::var("DIAG_UPWELL").is_ok() {
            eprintln!("deep water {:?}", deep.map(|d| d - 273.15));
            for b in [-8, -7, -6, 6, 7, 8] {
                let (mut n, mut up, mut wsum, mut last) = (0, 0, 0.0, 0.0);
                for i in 0..cells {
                    let lat = p.lat[i].to_degrees();
                    if s.land[i] || lat < b as f64 * 10.0 || lat >= (b + 1) as f64 * 10.0 {
                        continue;
                    }
                    let w = (0..12).map(|m| currents.upwelling[m][i]).sum::<f64>() / 12.0;
                    n += 1;
                    if w > 0.0 {
                        up += 1;
                    }
                    wsum += w;
                    last += lasting[i];
                }
                eprintln!(
                    "band {} sea {n} upwelling {up} mean W {:.2} m/yr lasting {:.2}",
                    b * 10,
                    wsum / n.max(1) as f64 * 3.156e7,
                    last / n.max(1) as f64
                );
            }
            let z = sea::zonal_sea(
                &p,
                &(0..cells)
                    .map(|i| if s.land[i] { f64::NAN } else { upwelling[i] })
                    .collect::<Vec<_>>(),
            );
            let line: Vec<String> = (-4..=4)
                .map(|b| format!("{}:{:.1}", b * 10, z.at((b as f64 * 10.0).to_radians())))
                .collect();
            let min = upwelling.iter().fold(0.0f64, |a, &v| a.min(v));
            eprintln!("upwell W/m2 {} min {min:.0}", line.join(" "));
        }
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
            let wind = std::env::var("DIAG_NOADV")
                .is_err()
                .then_some(east_year.as_slice());
            if std::env::var("DIAG_FLATMIX").is_err() {
                if let Some(k) = &eddy_k {
                    let new = mixed_depth(&p, tune, &t_sl, &temp.albedo, &months, k, &ice);
                    blend(&mut depth, &new);
                }
                if std::env::var("DIAG_MIX").is_ok() {
                    let line: Vec<String> = (-7..6)
                        .map(|b| {
                            let mut v: Vec<f64> = (0..cells)
                                .filter(|&i| {
                                    let l = p.lat[i].to_degrees();
                                    !s.land[i] && l >= b as f64 * 10.0 && l < (b + 1) as f64 * 10.0
                                })
                                .map(|i| depth[i])
                                .collect();
                            v.sort_by(f64::total_cmp);
                            format!(
                                "{}:{:.0}",
                                b * 10,
                                v.get(v.len() / 2).copied().unwrap_or(0.0)
                            )
                        })
                        .collect();
                    eprintln!("mix round {round} {}", line.join(" "));
                }
            }
            balance = Balance::new(&p, tune, &ice_share, &land, wind, &depth);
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
        if let Ok(path) = std::env::var("DIAG_SPEEDDUMP") {
            use std::fmt::Write as _;
            let mut out = String::from("m\tcell\tspeed\tmean\n");
            for m in 0..12 {
                for i in 0..cells {
                    let e = months[m].east[i];
                    let n = months[m].north[i];
                    let _ = writeln!(
                        out,
                        "{m}\t{i}\t{:.2}\t{:.2}",
                        water::surface_speed(tune, e, n, k[m][i]),
                        e.hypot(n) / tune.surface_wind
                    );
                }
            }
            let _ = std::fs::write(path, out);
        }
        if std::env::var("DIAG_DEBUG").is_ok() {
            for m in [0, 6] {
                let line: Vec<String> = (-6..=6)
                    .map(|b| {
                        let lat = (b as f64 * 10.0).to_radians();
                        let i = (0..cells)
                            .min_by(|&x, &y| {
                                (p.lat[x] - lat).abs().total_cmp(&(p.lat[y] - lat).abs())
                            })
                            .unwrap();
                        format!(
                            "{}:{:.1}e6/{:.2}",
                            b * 10,
                            k[m][i] / 1e6,
                            growth[m][i] * 86_400.0
                        )
                    })
                    .collect();
                eprintln!("K m{m} {}", line.join(" "));
            }
        }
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
        for pass in 0..passes {
            result.clear();
            stores.clear();
            for m in 0..12 {
                let input = water::MonthInput {
                    t_air: &air[m],
                    t_column: &column_t[m],
                    sst: &sst_in[m],
                    ice: &ice[m],
                    t_exchange: &exchange_in[m],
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
                    soil_rain: obs_soil.as_ref().map(|o| o[m].as_slice()),
                    capacity: &capacity,
                    ground_heat: &ground_heat[m],
                };
                let start = column.as_ref().map(|c| c[m].as_slice());
                let w = water::month(&p, tune, &input, &k[m], &mut store, start, &mut factors[m]);
                let _ = pass;
                result.push(w);
                stores.push(store.clone());
            }
            column = Some(std::array::from_fn(|m| result[m].rain.clone()));
        }
        carried = Some(store.clone());
        if std::env::var("DIAG_FIXEDSOIL").is_err() {
            capacity = root_zone(&p, tune, &result, obs_soil.as_ref(), days);
        }
        lap("water", &mut times);
        if let Ok(path) = std::env::var("DIAG_WDUMP") {
            if round + 1 == rounds {
                use std::fmt::Write as _;
                let mut out =
                    String::from("m\tcell\tland\tt_air\tt_col\tw\tws\tq\tevap\train\tfe\tfn\n");
                for (m, r) in result.iter().enumerate() {
                    for i in 0..cells {
                        let _ = writeln!(
                            out,
                            "{m}\t{i}\t{}\t{:.3}\t{:.3}\t{:.4}\t{:.4}\t{:.6e}\t{:.4}\t{:.4}\t{:.2}\t{:.2}",
                            s.land[i] as u8,
                            air[m][i],
                            column_t[m][i],
                            r.column[i],
                            r.saturation[i],
                            r.surface_humidity[i],
                            r.evaporation[i],
                            r.precipitation[i],
                            r.east_flux[i],
                            r.north_flux[i]
                        );
                    }
                }
                std::fs::write(path, out).unwrap();
            }
        }
        if std::env::var("DIAG_ZONAL").is_ok() && round + 1 == tune.rounds {
            let w = p.grid.areas();
            type F<'a> = &'a dyn Fn(usize, usize) -> f64;
            let list: [(&str, F); 4] = [
                ("E sea", &|m: usize, i: usize| result[m].evaporation[i]),
                ("P sea", &|m: usize, i: usize| result[m].precipitation[i]),
                ("K/1e6", &|m: usize, i: usize| k[m][i] / 1e6),
                ("W/ws", &|m: usize, i: usize| {
                    result[m].column[i] / result[m].saturation[i]
                }),
            ];
            for (name, f) in list {
                let mut line = String::new();
                for b in -4..=4 {
                    let (mut a, mut n) = (0.0, 0.0);
                    for i in 0..cells {
                        let lat = p.lat[i].to_degrees();
                        if s.land[i] || (lat - b as f64 * 15.0).abs() > 7.5 {
                            continue;
                        }
                        for m in 0..12 {
                            a += f(m, i) * w[i];
                            n += w[i];
                        }
                    }
                    line += &format!(" {}:{:.2}", b * 15, a / n);
                }
                eprintln!("zonal {name}{line}");
            }
        }
        for (d, w) in dry.iter_mut().zip(&result) {
            blend(d, &w.warming);
        }
        // A deep dry mixed layer needs ground that is dry through the
        // year (the aridity of Budyko 1974).
        let arid: Vec<f64> = (0..cells)
            .map(|i| (0..12).map(|m| result[m].dryness[i]).sum::<f64>() / 12.0)
            .collect();
        if let Ok(path) = std::env::var("DIAG_ARID_OUT") {
            let text: Vec<String> = arid.iter().map(|v| v.to_string()).collect();
            std::fs::write(path, text.join("\n")).unwrap();
        }
        let arid = match std::env::var("DIAG_ARID_IN") {
            Ok(path) => std::fs::read_to_string(path)
                .unwrap()
                .lines()
                .map(|l| l.parse().unwrap())
                .collect(),
            Err(_) => arid,
        };
        for d in dryness.iter_mut() {
            blend(d, &arid);
        }
        let switch = std::env::var("DIAG_CLOUDLESS").is_ok();
        for (m, d) in low_dryness.iter_mut().enumerate() {
            if switch {
                let a: Vec<f64> = (0..cells)
                    .map(|i| arid[i] * result[m].cloudless[i])
                    .collect();
                blend(d, &a);
            } else {
                blend(d, &arid);
            }
        }
        for (v, r) in vapor.iter_mut().zip(&result) {
            blend(v, &r.column);
        }
        for m in 0..12 {
            let q: Vec<f64> = (0..cells)
                .map(|i| match &obs_q {
                    Some(o) if o[m][i].is_finite() => {
                        let e = 611.2 * (17.67 * o[m][i] / (o[m][i] + 243.5)).exp();
                        let pa = s.atmosphere.surface_pressure_pa * s.air_mass[i];
                        0.622 * e / (pa - 0.378 * e)
                    }
                    _ => result[m].surface_humidity[i],
                })
                .collect();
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
        if std::env::var("DIAG_ALB").is_ok() && round + 1 == tune.rounds {
            // The yearly planetary albedo and the absorbed sunlight by band.
            let w = p.grid.areas();
            let mut line = String::new();
            for b in -8..8 {
                let (mut sa, mut si, mut n) = (0.0, 0.0, 0.0);
                for i in 0..cells {
                    let lat = p.lat[i].to_degrees();
                    if lat < b as f64 * 10.0 || lat >= (b + 1) as f64 * 10.0 {
                        continue;
                    }
                    for m in 0..12 {
                        sa += p.insolation[m][i] * temp.albedo[m][i] * w[i];
                        si += p.insolation[m][i] * w[i];
                    }
                    n += 12.0 * w[i];
                }
                line += &format!(" {}:{:.2}/{:.0}", b * 10, sa / si, (si - sa) / n);
            }
            eprintln!("albedo/absorbed{line}");
            // The implied poleward transport, in PW, from the net flux at
            // the top: sunlight and held infrared in, A + B T_air out.
            let a_olr = balance.a;
            let b_olr = balance.b;
            let r2 = s.radius_m * s.radius_m;
            let mut net: Vec<(f64, f64)> = (0..cells)
                .map(|i| {
                    let mut v = 0.0;
                    for m in 0..12 {
                        let tc = temp.sea_level_k[m][i];
                        let g = tc - tune.surface_lapse * s.height_m[i];
                        let held = held_longwave(s, g, cloud[m][i], low[m][i], tune.cloud_top_k);
                        v += p.insolation[m][i] * (1.0 - temp.albedo[m][i]) + held
                            - a_olr
                            - b_olr * temp.air_k[m][i];
                    }
                    (p.lat[i], v / 12.0 * w[i] * r2)
                })
                .collect();
            net.sort_by(|x, y| x.0.total_cmp(&y.0));
            let total: f64 = net.iter().map(|x| x.1).sum();
            let mut acc = 0.0;
            let mut k = 0;
            let mut line = format!("transport PW (residual {:.2})", total / 1e15);
            for b in -8..=8 {
                let lat = (b as f64 * 10.0).to_radians();
                while k < net.len() && net[k].0 < lat {
                    acc += net[k].1;
                    k += 1;
                }
                line += &format!(" {}:{:.2}", b * 10, (acc - total * 0.0) / 1e15);
            }
            eprintln!("{line}");
            let mut sea: Vec<(f64, f64)> = (0..cells)
                .filter(|&i| !s.land[i])
                .map(|i| (p.lat[i], -forcing[i] * w[i] * r2))
                .collect();
            sea.sort_by(|x, y| x.0.total_cmp(&y.0));
            let (mut acc, mut k) = (0.0, 0);
            let mut line = String::from("ocean PW");
            for b in -8..=8 {
                let lat = (b as f64 * 10.0).to_radians();
                while k < sea.len() && sea[k].0 < lat {
                    acc += sea[k].1;
                    k += 1;
                }
                line += &format!(" {}:{:.2}", b * 10, acc / 1e15);
            }
            let edges =
                [0, 1].map(|h| months.iter().map(|m| m.highs[h]).sum::<f64>() / 12.0 * 57.3);
            eprintln!("{line} highs {:.1} {:.1}", edges[0], edges[1]);
        }
        if let (Ok(list), true) = (std::env::var("DIAG_CELL"), round + 1 == tune.rounds) {
            for pair in list.split(';') {
                let v: Vec<f64> = pair.split(',').map(|x| x.parse().unwrap()).collect();
                let (la, lo) = (v[0].to_radians(), v[1].to_radians());
                let k = p.grid.cell_of(crate::grid::normalize([
                    la.cos() * lo.cos(),
                    la.cos() * lo.sin(),
                    la.sin(),
                ]));
                let y = |f: &dyn Fn(usize) -> f64| (0..12).map(f).sum::<f64>() / 12.0;
                let h = tune.surface_lapse * s.height_m[k];
                eprintln!(
                    "cell {:.1},{:.1} h {:.0} land {} S {:.0} al {:.3} cl {:.2} ts {:.1} ta {:.1} dry {:.1} tsl {:.1} out {:.1} heat {:.1} fix {:.1} g {:.1}",
                    p.lat[k].to_degrees(),
                    p.grid.lat_lon(k).1.to_degrees(),
                    s.height_m[k],
                    s.land[k],
                    y(&|m| p.insolation[m][k]),
                    y(&|m| temp.albedo[m][k]),
                    y(&|m| cloud[m][k]),
                    y(&|m| temp.sea_level_k[m][k]) - 273.15,
                    y(&|m| temp.air_k[m][k]) - 273.15,
                    y(&|m| dry[m][k]),
                    y(&|m| t_sl[m][k]) - 273.15 - h,
                    y(&|m| air[m][k]) - 273.15,
                    forcing[k],
                    y(&|m| fix[m][k]),
                    balance.exchange[k],
                );
                if std::env::var("DIAG_CELL_MONTHS").is_ok() {
                    for m in 0..12 {
                        eprintln!(
                            "  m{m:2} S {:.0} al {:.2} cl {:.2} ts {:.1} ta {:.1} dry {:.1} out {:.1} soil {:.0} snow {:.0} rain {:.1} warm {:.1} dness {:.2}",
                            p.insolation[m][k],
                            temp.albedo[m][k],
                            cloud[m][k],
                            temp.sea_level_k[m][k] - 273.15 - h,
                            temp.air_k[m][k] - 273.15 - h,
                            dry[m][k],
                            air[m][k] - 273.15,
                            stores[m].soil[k],
                            stores[m].snow[k],
                            result[m].precipitation[k] * 86_400.0,
                            result[m].warming[k],
                            result[m].dryness[k],
                        );
                    }
                }
            }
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
    let obs_rain = obs::wanted("rain").then(|| obs::field("precipitation", cells));
    field(Output::Precipitation, &|m, i| {
        let model = water[m].precipitation[i];
        match &obs_rain {
            Some(o) if o[m][i].is_finite() => o[m][i],
            _ => model,
        }
    });
    field(Output::Snowfall, &|m, i| water[m].snowfall[i]);
    field(Output::Humidity, &|m, i| {
        if std::env::var("DIAG_VN").is_ok() {
            return water[m].north_flux[i];
        }
        if std::env::var("DIAG_W").is_ok() {
            return water[m].column[i];
        }
        if std::env::var("DIAG_SPREAD").is_ok() {
            return water[m].spread[i];
        }
        if std::env::var("DIAG_RH").is_ok() {
            return water[m].column[i] / water[m].saturation[i];
        }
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
    if let Ok(path) = std::env::var("DIAG_DUMP") {
        let mut text =
            String::from("cell\tlat\tlon\tland\theight\tneighbors\train_year\tt_min\tt_max\n");
        for i in 0..cells {
            let (la, lo) = p.grid.lat_lon(i);
            let nb: Vec<String> = p
                .grid
                .edges(i)
                .iter()
                .map(|e| e.neighbor.to_string())
                .collect();
            let rain = (0..12).map(|m| water[m].precipitation[i]).sum::<f64>() / 12.0;
            let t: Vec<f64> = (0..12).map(|m| air[m][i] - 273.15).collect();
            let (lo_t, hi_t) = t
                .iter()
                .fold((f64::MAX, f64::MIN), |a, &v| (a.0.min(v), a.1.max(v)));
            text += &format!(
                "{i}\t{:.3}\t{:.3}\t{}\t{:.0}\t{}\t{rain:.3}\t{lo_t:.2}\t{hi_t:.2}\n",
                la.to_degrees(),
                lo.to_degrees(),
                u8::from(s.land[i]),
                s.height_m[i],
                nb.join(",")
            );
        }
        std::fs::write(path, text).expect("dump");
    }
    let unsettled = (0..12).filter(|&m| !water[m].settled).collect();
    Climate {
        n,
        fields,
        times,
        unsettled,
    }
}
