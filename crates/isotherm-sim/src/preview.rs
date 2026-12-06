//! The climate model with the statistical-dynamical air of tier 2.
//!
//! The run has the surface, the ocean, the water, and the ledger. Its air is
//! the zonal model with the damped mode of `air.rs`, and the energy balance of
//! each cell is solved for the sea-level temperature of the cell.

use isotherm_fields::Means;
use isotherm_world::World;

use crate::advection::Advection;
use crate::air::Air;
use crate::circulation::{Circulation, east_north};
static GMS: std::sync::OnceLock<Option<(f64, f64, f64)>> = std::sync::OnceLock::new();
static GMS_D: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
static STC: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
static SLW: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
static DSE: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
static EIS: std::sync::OnceLock<Option<[f64; 6]>> = std::sync::OnceLock::new();

/// R12 loop: ISOTHERM_EIS=max,rh,blend,overlap,warm,mix_km.
fn eis_switch() -> Option<[f64; 6]> {
    *EIS.get_or_init(|| {
        let v = std::env::var("ISOTHERM_EIS").ok()?;
        let x: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
        let get = |k: usize, d: f64| x.get(k).copied().unwrap_or(d);
        Some([
            get(0, 1.0),
            get(1, 1.0),
            get(2, 0.0),
            get(3, 0.0),
            get(4, 0.0),
            get(5, 0.0),
        ])
    })
}

/// The temperature of saturated air with the moist static energy of air at
/// `t` and the relative humidity `rh`, at the pressure `ps`.
fn moist_start(t: f64, rh: f64, ps: f64, cp: f64, lv: f64) -> f64 {
    let h = cp * t + lv * rh * saturation(t, ps).0;
    let mut x = t;
    for _ in 0..6 {
        let (q, dq) = saturation(x, ps);
        x -= (cp * x + lv * q - h) / (cp + lv * dq);
    }
    x
}
static LTS_RH: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
use crate::grid::{Grid, dot};
use crate::humidity::Humidity;
use crate::ice_drift::{self, Drift, DriftParams, Heat};
use crate::ledger::Ledger;
use crate::model::{HUMIDITY_CYCLES, Params, RunState, SNOW_BANDS};
use crate::ocean::{Ocean, Water};
use crate::progress::{RunEnd, YearSummary};
use crate::setup::{Setup, State};
use crate::solver::Solver;
use crate::sun::insolation;
use crate::water::{self, DAY_S, WaterState};
use crate::{STEPS_PER_MONTH, STEPS_PER_YEAR};

/// `x` and at least `lo`. Unlike `f64::max`, it keeps a NaN for the check
/// of the run.
fn at_least(x: f64, lo: f64) -> f64 {
    if x < lo { lo } else { x }
}

/// `x` and at most `hi`. Unlike `f64::min`, it keeps a NaN.
fn at_most(x: f64, hi: f64) -> f64 {
    if x > hi { hi } else { x }
}

/// 0, or `x` if it is not finite, for the check of the run.
fn zero_or_bad(x: f64) -> f64 {
    if x.is_finite() { 0.0 } else { x }
}

/// Bolton (1980), as the preview was tuned with it: `q_s = min(0.622 e_s / p, 1)`
/// and its slope by the temperature.
fn saturation(t: f64, pressure_pa: f64) -> (f64, f64) {
    let t = t.max(100.0);
    let es = 611.2 * (17.67 * (t - 273.15) / (t - 29.65)).exp();
    let q = (0.622 * es / pressure_pa).min(1.0);
    (q, q * 17.67 * 243.5 / ((t - 29.65) * (t - 29.65)))
}

/// R6 loop: the potential temperature at 700 hPa of the free air, in K,
/// from the moist pseudo-adiabat of saturated air at `t0`, in K, and the
/// surface pressure `ps`, in Pa: dT/dp = (R T + L q_s) / (p (c_p + L² q_s
/// ε / (R T²))) (e.g. Wallace and Hobbs 2006, Sect. 3.7).
fn theta_700(t0: f64, ps: f64, gas: f64, cp: f64, lv: f64) -> f64 {
    let top = 70_000.0_f64.min(ps);
    let steps = 12;
    let dp = (top - ps) / steps as f64;
    let (mut t, mut p) = (t0, ps);
    for _ in 0..steps {
        let q = saturation(t, p).0;
        let slope = (gas * t + lv * q) / (p * (cp + lv * lv * q * 0.622 / (gas * t * t)));
        t += slope * dp;
        p += dp;
    }
    t * (100_000.0 / top).powf(gas / cp)
}

/// The relative humidity of the infrared of a cell with the humidity `q`
/// and the free air at `ts`, with the saturation of the gray band.
pub fn infrared_humidity(q: f64, ts: f64, pressure_pa: f64) -> f64 {
    (q / crate::model::saturation(ts, pressure_pa).0).clamp(0.05, 1.0)
}

/// R7 loop: ISOTHERM_P="name=value,..." sets constants of Params on any
/// start, for the warm starts of the loop.
fn loop_params(mut params: Params) -> Params {
    if let Ok(list) = std::env::var("ISOTHERM_P") {
        for item in list.split(',') {
            if let Some((k, v)) = item.split_once('=')
                && let (Some(t), Ok(v)) = (crate::tunable::tunable(k), v.parse::<f64>())
            {
                (t.set)(&mut params, v);
            }
        }
    }
    params
}

/// The bands of 2° of latitude of the air that rains.
pub const RAIN_BANDS: usize = 90;

/// The band of [`RAIN_BANDS`] of the latitude `lat`, in radians.
pub fn rain_band(lat: f64) -> usize {
    (((lat.to_degrees() + 90.0) / 2.0) as usize).min(RAIN_BANDS - 1)
}

/// The share of the band mean in the temperature of the rain at the
/// latitude `lat`, in radians: `exp(−y² / 2L²)`, the meridional shape of
/// the equatorial Kelvin wave, with the equatorial deformation radius
/// `L = sqrt(c / β)` of the gravity wave speed `c`.
pub fn rain_share(lat: f64, wave_speed: f64, omega: f64, radius_m: f64) -> f64 {
    let beta = 2.0 * omega.abs() / radius_m;
    if beta <= 0.0 {
        return 1.0;
    }
    let y = radius_m * lat;
    (-y * y * beta / (2.0 * wave_speed)).exp()
}

/// The weight of each rain band `j` in the temperature of the rain of
/// band `k`, at `k * RAIN_BANDS + j`: [`rain_share`] of the distance
/// between the centers of the bands, so the weak temperature gradient holds
/// within the equatorial deformation radius.
pub fn rain_kernel(wave_speed: f64, omega: f64, radius_m: f64) -> Vec<f64> {
    let center = |k: usize| (2.0 * k as f64 - 89.0).to_radians();
    (0..RAIN_BANDS * RAIN_BANDS)
        .map(|e| {
            let d = center(e / RAIN_BANDS) - center(e % RAIN_BANDS);
            rain_share(d, wave_speed, omega, radius_m)
        })
        .collect()
}

/// The parts of a run that a start or a restore makes.
struct PreviewParts {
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
/// Loop: the boxes of ISOTHERM_CBOX, `name,south,north,west,east;...`.
fn cboxes() -> &'static [(String, f64, f64, f64, f64)] {
    static BOXES: std::sync::OnceLock<Vec<(String, f64, f64, f64, f64)>> =
        std::sync::OnceLock::new();
    BOXES.get_or_init(|| {
        std::env::var("ISOTHERM_CBOX")
            .unwrap_or_default()
            .split(';')
            .filter_map(|b| {
                let v: Vec<&str> = b.split(',').collect();
                let n = |k: usize| v.get(k)?.parse::<f64>().ok();
                Some((v.first()?.to_string(), n(1)?, n(2)?, n(3)?, n(4)?))
            })
            .collect()
    })
}

/// The latitude shape of the synoptic eddy energy, from 0 to 1.
/// R15 loop: the switch of the advective mixed layer.
fn aml_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("ISOTHERM_AML").is_ok_and(|v| v != "0"))
}

fn syn_shape(lat: f64) -> f64 {
    let env = |k: &str, d: f64| -> f64 {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let (peak, width, trop) = (
        env("ISOTHERM_Q_PEAK", 45.0),
        env("ISOTHERM_Q_WIDTH", 15.0),
        env("ISOTHERM_Q_TROP", 0.1),
    );
    trop + (1.0 - trop) * (-((lat.abs() - peak) / width).powi(2)).exp()
}

/// `c5_syn` of `A_T = c5 √K`, in m (Willeit et al. 2022, Table A4).
const SYN_C5_M: f64 = 2.0e5;
/// `c6_syn` of `A_q = c6 K`, in s (Willeit et al. 2022, Table A4).
const SYN_C6_S: f64 = 2.0e4;
/// `c7_syn` of `U_syn = c7 √K` (Willeit et al. 2022, Table A4).
const SYN_C7: f64 = 0.7;

pub struct PreviewModel {
    setup: Setup,
    state: State,
    ledger: Ledger,
    grid: Grid,
    solver: Solver,
    ocean: Ocean,
    drift: Drift,
    /// Whether each cell had sea ice before the drift of the step.
    frozen: Vec<bool>,
    circulation: Circulation,
    air: Air,
    humidity: Humidity,
    /// The transport of the heat of the columns by the wind.
    advection: Advection,
    /// The heat capacity of each cell in the transport of heat.
    capacity: Vec<f64>,
    /// Whether each year prints the sub-steps of the transport of heat, if
    /// `ISOTHERM_LOG_TRANSPORT` is set.
    log_transport: bool,
    /// The water of each cell.
    moisture: WaterState,
    /// The precipitation, the snowfall, and the runoff of each cell, in
    /// kg/(m² s) in a step and in mm/day after it, and its cloud cover.
    precip: Vec<f64>,
    /// R3 loop: the running mean of the rain that heats the zonal model.
    lh_rain: Vec<f64>,
    /// The evaporation of each cell, negative for dew, in the units of
    /// `precip`.
    evap: Vec<f64>,
    /// The light that the surface of each cell absorbs in the step, in
    /// W/m².
    surface_light: Vec<f64>,
    /// The equilibrium evaporation of the light of the ground of each land
    /// cell in the step, in kg/(m² s), which bounds its evaporation.
    ground_most: Vec<f64>,
    /// 1 where the equilibrium evaporation bounds the evaporation of the
    /// open sea in the step, else 0.
    capped: Vec<f64>,
    /// The water that the transport and the evaporation of the step
    /// before brought to each column, `C + E`, in kg/(m² s).
    supply: Vec<f64>,
    dbg_r: Vec<f64>,
    /// R8 loop: the rain parts and humidity of each cell (converged, drizzle, saturated, q/qs of the rain, q/qs of the air).
    dbgw: Vec<[f64; 5]>,
    /// R8 loop: land bands 10-30, 30-50, 50-70 N by year, JJA, DJF.
    dbgw_acc: [[[f64; 11]; 3]; 3],
    evap_prev: Vec<f64>,
    conv: Vec<f64>,
    conv_tmp: Vec<f64>,
    conv_avg: Vec<f64>,
    mass_mode: bool,
    usyn_on: bool,
    dbg: [[f64; 7]; 7],
    dbgz: [[f64; 5]; 16],
    /// R12 loop: sea area, EIS, low cloud, cloud, by 10° band.
    dbgeis: [[f64; 4]; 18],
    /// R13 loop: the sums of the vapor flux of each cell: advection east,
    /// north, diffusion east, north, wind east, north, the carried column,
    /// count, P, E, the column.
    dbgqf: Vec<[f64; 13]>,
    /// R15 loop: the zonal model by season (DJF, JJA) and band: u1, u2, v2, w*, eddy flux, stress, count.
    dbgzz: Vec<[f64; 7]>,
    /// R15 loop: the air temperature of the advective mixed layer, in K.
    aml_t: Vec<f64>,
    /// R16 loop: the wind speed of the sea evaporation, with the gust.
    dbg_speed: Vec<f64>,
    /// R16 loop: the sea minus air temperature of a sea cell, in K.
    sea_dt: Vec<f64>,
    /// R13 loop: the shape of the vapor diffusivity at the 37 edges of the
    /// 5° bands from the south pole, and its yearly sums.
    qd_shape: [f64; 37],
    /// R13 loop: the wind of the vapor with the thermal wind (ISOTHERM_QTW).
    qtw_wind: Vec<crate::grid::Vector>,
    qd_shape_sum: [f64; 38],
    dbgo: [[f64; 4]; 4],
    dbgp: [[f64; 6]; 8],
    /// Loop: the sums of C, E, P of the boxes of ISOTHERM_CBOX, for the
    /// year, JJA and DJF: count, C, E, P.
    dbgc: Vec<[[f64; 11]; 15]>,
    /// R5 loop: the column energy budget of the boxes of ISOTHERM_CBOX, for
    /// the land in the box and the sea of its latitude band, JJA and DJF.
    dbge: Vec<[[[f64; 11]; 14]; 2]>,
    /// R8 loop: the sea of each box of ISOTHERM_CBOX: the count and the cloud of each kind.
    dbgk: Vec<[f64; 7]>,
    e_asr: Vec<f64>,
    e_olr: Vec<f64>,
    e_t0: Vec<f64>,
    e_adv: Vec<f64>,
    /// R11 loop: the energy that the divergent circulation brings to each
    /// cell (ISOTHERM_GMS), W/m², and the sums of the global fixer.
    e_gms: Vec<f64>,
    gms_fix: [f64; 3],
    e_ground: Vec<f64>,
    oht: [f64; 37],
    /// R5 loop: the heat of the diffusion and the advection of the air per
    /// 5° band, in W, summed over the steps of the year.
    aht: [f64; 36],
    aht_parts: [f64; 2],
    /// R10 loop: per 10° band, area, sun, ASR, clear ASR, OLR, clear OLR,
    /// cloud, ice, land, summed over the steps of the year (area-weighted).
    zrad: [[f64; 10]; 18],
    /// R8 loop: the heat that the ocean diffusion and the ocean advection
    /// made, summed over the steps, in W.
    oht_parts: [f64; 2],
    oht_deep: Vec<f64>,
    snowfall: Vec<f64>,
    runoff: Vec<f64>,
    cloud: Vec<f64>,
    /// The rain band of each cell, the share of the band mean in the
    /// temperature of the rain of each cell, the area of each band, and the
    /// mean sea-level temperature of each band in the step, in K.
    rain_band: Vec<u8>,
    rain_share: Vec<f64>,
    rain_kernel: Vec<f64>,
    rain_t: Vec<f64>,
    /// R6 loop: the largest low cloud of the stability (ISOTHERM_LTS).
    lts: Option<f64>,
    /// R7 loop: the share of the column water below the top of the
    /// boundary layer in the infrared humidity (ISOTHERM_IR_COL).
    ir_col: Option<f64>,
    /// R7 loop: the kind of the cloud of each cell (0 humidity, 1
    /// convection, 2 stability) and the switch ISOTHERM_CTOP.
    cloud_kind: Vec<u8>,
    ctop: Option<(f64, f64)>,
    /// R7 loop: ISOTHERM_CRE_WTG=1 spreads the heating of the anvils over
    /// the band; the heating of each band of the step before, in W/m², and
    /// the sums of the step.
    cre_wtg: bool,
    cre_band: Vec<f64>,
    cre_sum: Vec<f64>,
    zeros: Vec<f64>,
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
}

/// The last value of the saved air of a run. A saved air with no tag, or of
/// another length, does not fit, and the run starts its air cold.
pub const PREVIEW_TAG: f64 = 7.59e3;

impl PreviewModel {
    /// The temperature 2 m above the surface of each cell, in K: the
    /// temperature at sea level.
    pub fn air_2m_k(&self) -> &[f64] {
        &self.state.temperature
    }

    /// The flux into the air of each cell. The preview does not have it.
    pub fn air_flux(&self) -> &[f64] {
        &self.zeros
    }

    /// The evaporation of each cell in the last step, in mm/day, negative
    /// for dew.
    pub fn evaporation(&self) -> &[f64] {
        &self.evap
    }

    /// The light that the surface of each cell absorbed in the last step,
    /// in W/m².
    pub fn surface_light_w(&self) -> &[f64] {
        &self.surface_light
    }

    /// The bound on the evaporation of the ground of each land cell in the
    /// last step, in kg/(m² s).
    pub fn ground_bound(&self) -> &[f64] {
        &self.ground_most
    }

    /// 1 for each cell where the equilibrium evaporation bounded the
    /// evaporation of the open sea in the last step, else 0.
    pub fn evaporation_capped(&self) -> &[f64] {
        &self.capped
    }

    /// A run that starts at the local radiative balance of each cell.
    pub fn new(world: &World, face_size: usize) -> PreviewModel {
        PreviewModel::with_params(world, face_size, Params::earth())
    }

    pub fn with_params(world: &World, face_size: usize, params: Params) -> PreviewModel {
        let params = loop_params(params);
        let grid = Grid::new(face_size);
        let setup = Setup::new(world, &grid, params);
        let state = setup.initial_state(&grid);
        let moisture = setup.initial_water(&state);
        let circulation = Circulation::new(&grid, &setup, &state.temperature);
        let humidity = Humidity::new(&grid, &setup, None);
        let air = Air::new(&grid, &setup);
        let parts = PreviewParts {
            state,
            moisture,
            ledger: Ledger::new(face_size),
            circulation,
            humidity,
            air,
            spin_up_air: true,
        };
        PreviewModel::build(grid, setup, parts)
    }

    fn build(grid: Grid, setup: Setup, parts: PreviewParts) -> PreviewModel {
        let PreviewParts {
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
        let rain_band: Vec<u8> = (0..n).map(|i| rain_band(grid.lat_lon(i).0) as u8).collect();
        let wave_speed = air.reference_wave_speed();
        let rain_share = (0..n)
            .map(|i| rain_share(grid.lat_lon(i).0, wave_speed, setup.omega, setup.radius_m))
            // R9 loop: ISOTHERM_RSHARE=k scales the share of the band mean
            // (diagnostic of the weak temperature gradient of the rain).
            .map(|w| {
                w * std::env::var("ISOTHERM_RSHARE")
                    .ok()
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(1.0)
            })
            .collect();
        let rain_kernel = rain_kernel(wave_speed, setup.omega, setup.radius_m);
        let mut model = PreviewModel {
            advection: Advection::new(&grid),
            capacity: zeros(),
            log_transport: std::env::var_os("ISOTHERM_LOG_TRANSPORT").is_some(),
            circulation,
            air,
            humidity,
            moisture,
            precip: zeros(),
            lh_rain: zeros(),
            evap: zeros(),
            surface_light: zeros(),
            ground_most: zeros(),
            capped: zeros(),
            supply: zeros(),
            dbg_r: zeros(),
            dbgw: vec![[0.0; 5]; n],
            dbgw_acc: [[[0.0; 11]; 3]; 3],
            evap_prev: zeros(),
            conv: zeros(),
            conv_tmp: zeros(),
            conv_avg: zeros(),
            usyn_on: std::env::var("ISOTHERM_USYN").is_ok_and(|v| v == "1"),
            mass_mode: std::env::var("ISOTHERM_RAIN_C").is_ok_and(|v| v == "mass"),
            dbg: [[0.0; 7]; 7],
            dbgz: [[0.0; 5]; 16],
            dbgeis: [[0.0; 4]; 18],
            dbgqf: vec![[0.0; 13]; grid.len()],
            dbgzz: vec![[0.0; 7]; 2 * crate::zonal::BANDS],
            aml_t: Vec::new(),
            dbg_speed: Vec::new(),
            sea_dt: Vec::new(),
            qd_shape: [0.0; 37],
            qtw_wind: vec![[0.0; 3]; grid.len()],
            qd_shape_sum: [0.0; 38],
            dbgo: [[0.0; 4]; 4],
            dbgp: [[0.0; 6]; 8],
            dbgc: vec![[[0.0; 11]; 15]; cboxes().len()],
            dbge: vec![[[[0.0; 11]; 14]; 2]; cboxes().len()],
            dbgk: vec![[0.0; 7]; cboxes().len()],
            e_asr: zeros(),
            e_olr: zeros(),
            e_t0: zeros(),
            e_adv: zeros(),
            e_gms: zeros(),
            gms_fix: [0.0; 3],
            e_ground: zeros(),
            oht: [0.0; 37],
            aht: [0.0; 36],
            aht_parts: [0.0; 2],
            zrad: [[0.0; 10]; 18],
            oht_parts: [0.0; 2],
            oht_deep: zeros(),
            snowfall: zeros(),
            runoff: zeros(),
            cloud: zeros(),
            rain_band,
            rain_share,
            rain_kernel,
            rain_t: vec![0.0; RAIN_BANDS],
            lts: std::env::var("ISOTHERM_LTS")
                .ok()
                .and_then(|v| v.parse().ok()),
            cloud_kind: vec![0; n],
            cre_wtg: std::env::var("ISOTHERM_CRE_WTG").is_ok_and(|v| v == "1"),
            cre_band: vec![0.0; RAIN_BANDS],
            cre_sum: vec![0.0; RAIN_BANDS],
            ctop: std::env::var("ISOTHERM_CTOP").ok().and_then(|v| {
                let (a, b) = v.split_once(',')?;
                Some((a.parse().ok()?, b.parse().ok()?))
            }),
            ir_col: std::env::var("ISOTHERM_IR_COL")
                .ok()
                .and_then(|v| v.parse::<f64>().ok()),
            zeros: zeros(),
            out_circulation: std::array::from_fn(|_| zeros()),
            solver: Solver::new(&grid),
            ocean: Ocean::new(&grid),
            drift: Drift::default(),
            frozen: vec![false; n],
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

    /// Moves the sea ice with the wind at 10 m. Ice that drifts into open
    /// water takes the heat of the water.
    fn drift_ice(&mut self) {
        let s = &self.setup;
        let p = &s.params;
        let st = &mut self.state;
        let drift = DriftParams {
            factor: p.ice_drift_factor,
            angle: p.ice_drift_angle_deg.to_radians(),
            max_fraction: p.max_ice_fraction,
            radius_m: s.radius_m,
        };
        for (f, &ice) in self.frozen.iter_mut().zip(&st.ice) {
            *f = ice > 0.0;
        }
        self.drift.step(
            &self.grid,
            &s.land,
            self.air.wind(),
            &drift,
            s.dt,
            &mut st.ice,
            &mut st.ice_fraction,
            &mut st.snow,
            SNOW_BANDS,
            &mut st.ground,
        );
        let heat = Heat {
            freezing_k: p.freezing_k,
            air_capacity: s.air_capacity,
            ocean_capacity: p.ocean_capacity,
            ice_latent: p.ice_density * p.fusion,
            fusion: p.fusion,
        };
        for i in 0..self.grid.len() {
            if s.land[i] {
                continue;
            }
            let k = i * SNOW_BANDS;
            let cell = [st.ice[i], st.ice_fraction[i], st.snow[k], st.temperature[i]];
            [st.ice[i], st.ice_fraction[i], st.snow[k], st.temperature[i]] =
                ice_drift::settle(self.frozen[i], cell, &heat);
        }
    }

    /// Diffuses the heat of the mixed layer between the sea cells. The heat
    /// that reaches a cell under ice melts the ice from below.
    fn transport_ocean_heat(&mut self) {
        self.drift_ice();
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
        // The temperature before the transport, for the heat that it
        // brings to each cell.
        self.h.copy_from_slice(&st.temperature);
        self.oht_deep.copy_from_slice(&st.deep);
        let r2 = s.radius_m * s.radius_m;
        let deep_c = self.circulation.deep_capacity();
        // R8 loop: the heat of the sea, in J, and the heat that went to the
        // frozen cells, in W.
        let content = |water: &[Water], t: &[f64], deep: &[f64], grid: &Grid| -> f64 {
            (0..n)
                .filter(|&i| water[i] != Water::Land)
                .map(|i| {
                    let top = if water[i] == Water::Open {
                        capacity * t[i]
                    } else {
                        0.0
                    };
                    grid.area(i) * r2 * (top + deep_c * deep[i])
                })
                .sum()
        };
        let to_ice = |water: &[Water], heat: &[f64], grid: &Grid| -> f64 {
            (0..n)
                .filter(|&i| water[i] == Water::Frozen)
                .map(|i| grid.area(i) * r2 * heat[i])
                .sum()
        };
        let h0 = content(&self.water, &st.temperature, &st.deep, &self.grid);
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
        let h1 = content(&self.water, &st.temperature, &st.deep, &self.grid);
        let f1 = to_ice(&self.water, &self.rhs, &self.grid);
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
        let h2 = content(&self.water, &st.temperature, &st.deep, &self.grid);
        let f2 = to_ice(&self.water, &self.rhs, &self.grid);
        let made_d = (h1 - h0) / s.dt + f1;
        let made_a = (h2 - h1) / s.dt + (f2 - f1);
        self.oht_parts[0] += made_d;
        self.oht_parts[1] += made_a;
        // R8 loop: a global fixer takes the heat that the numerics of the
        // transport made out of the open water, the same in each cell, so
        // the transport keeps the heat (the global energy fixer of CAM,
        // Neale et al. 2010). ISOTHERM_OFIX=0 turns it off.
        if std::env::var("ISOTHERM_OFIX").map_or(true, |v| v != "0") {
            let open: f64 = (0..n)
                .filter(|&i| self.water[i] == Water::Open)
                .map(|i| self.grid.area(i) * r2 * capacity)
                .sum();
            if open > 0.0 {
                let dt_fix = (made_d + made_a) * s.dt / open;
                for i in 0..n {
                    if self.water[i] == Water::Open {
                        st.temperature[i] -= dt_fix;
                    }
                }
            }
        }
        for i in 0..n {
            self.h[i] = capacity * (st.temperature[i] - self.h[i]) / s.dt;
        }
        // O1 loop: the heat that the ocean brings to each 5° band, in W.
        let deep_capacity = self.circulation.deep_capacity();
        for i in 0..n {
            if s.land[i] {
                continue;
            }
            let top = if self.water[i] == Water::Open {
                self.h[i]
            } else {
                self.rhs[i]
            };
            let deep = deep_capacity * (st.deep[i] - self.oht_deep[i]) / s.dt;
            let lat = self.grid.lat_lon(i).0.to_degrees();
            let k = (((lat + 90.0) / 5.0) as usize).min(35);
            self.oht[k] += (top + deep) * self.grid.area(i) * s.radius_m * s.radius_m;
        }
        self.oht[36] += 1.0;
        let latent = p.ice_density * p.fusion;
        for i in 0..n {
            if self.water[i] != Water::Frozen {
                continue;
            }
            let melt = s.dt * self.rhs[i] / latent;
            let ice = st.ice[i];
            if melt >= ice {
                st.ice[i] = 0.0;
                st.ice_fraction[i] = zero_or_bad(st.ice_fraction[i]);
                st.temperature[i] = p.freezing_k + (melt - ice) * latent / capacity;
            } else {
                let a = st.ice_fraction[i];
                st.ice_fraction[i] = at_least(a - a / (2.0 * ice) * melt, 1e-3);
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
        // R3 loop switch: a warm anomaly over land counts by the depth of
        // the mixed layer, deep over dry ground and shallow over wet ground.
        // ISOTHERM_HL=w_dry,w_wet.
        if let Some((dry, wet)) = std::env::var("ISOTHERM_HL").ok().and_then(|v| {
            let (a, b) = v.split_once(',')?;
            Some((a.parse::<f64>().ok()?, b.parse::<f64>().ok()?))
        }) {
            let p = &s.params;
            // The cold anomalies of the sea count by ISOTHERM_HL_SEA.
            let sea_cold = std::env::var("ISOTHERM_HL_SEA")
                .ok()
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(1.0);
            // With ISOTHERM_LCL=z_ref (m), the weight of warm land is
            // z_LCL / z_ref, clamped to [w_dry, w_wet] read as [min, max].
            let lcl_ref = std::env::var("ISOTHERM_LCL")
                .ok()
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0);
            let warm: Vec<f64> = (0..n)
                .map(|i| {
                    if s.land[i] && lcl_ref > 0.0 {
                        // The mixed layer reaches the lifting condensation
                        // level, 125 m (T - T_d) = 25 m (100 - RH%)
                        // (Lawrence 2005).
                        let q = water::humidity_at_height(
                            self.moisture.humidity[i],
                            s.height_m[i],
                            s.humidity_scale_m,
                        );
                        let t = self.lap[i] - s.lapse * s.height_m[i];
                        let rh =
                            (q / saturation(t, s.atmosphere.surface_pressure_pa).0).clamp(0.0, 1.0);
                        (2500.0 * (1.0 - rh) / lcl_ref).clamp(dry, wet)
                    } else if s.land[i] {
                        let beta = water::wetness(p, self.moisture.soil[i]);
                        dry + (wet - dry) * beta
                    } else {
                        1.0
                    }
                })
                .collect();
            let cold: Vec<f64> = (0..n)
                .map(|i| if s.land[i] { 1.0 } else { sea_cold })
                .collect();
            // R9 loop: ISOTHERM_MWTG=1 leaves the temperature of the sea
            // level out of the forcing of the damped mode by the share of
            // the weak temperature gradient: within the equatorial
            // deformation radius the free troposphere has no temperature
            // anomaly, and the rain heating alone forces the deep
            // circulation (Sobel and Bretherton 2000; Bretherton and Sobel
            // 2002).
            // ISOTHERM_MWTG=2 does it over the sea only: the heat low of
            // land is shallow (Racz and Smith 1999).
            let mwtg = std::env::var("ISOTHERM_MWTG")
                .ok()
                .and_then(|v| v.parse::<u8>().ok())
                .unwrap_or(0);
            let (warm, cold) = if mwtg > 0 {
                let keep = |x: &Vec<f64>| {
                    x.iter()
                        .zip(&self.rain_share)
                        .zip(&s.land)
                        .map(|((a, w), &l)| {
                            if l && mwtg == 2 {
                                *a
                            } else {
                                a * (1.0 - w.clamp(0.0, 1.0))
                            }
                        })
                        .collect::<Vec<f64>>()
                };
                (keep(&warm), keep(&cold))
            } else {
                (warm, cold)
            };
            self.air.set_weight(&self.grid, &warm, &cold);
        }
        // R3 loop switch: the zonal mean of the latent heat of the rain
        // forces the zonal model, as an equivalent temperature
        // tau L_v P g / (c_p p_s). ISOTHERM_LHZ=tau_days,memory_days.
        if let Some((tau, memory)) = std::env::var("ISOTHERM_LHZ").ok().and_then(|v| {
            let (a, b) = v.split_once(',')?;
            Some((
                a.parse::<f64>().ok()? * DAY_S,
                b.parse::<f64>().ok()? * DAY_S,
            ))
        }) {
            let p = &s.params;
            let k = tau * p.lv * s.gravity / (p.cp * s.atmosphere.surface_pressure_pa);
            let a = (s.dt / memory.max(s.dt)).min(1.0);
            for (m, r) in self.lh_rain.iter_mut().zip(&self.moisture.rain) {
                *m += a * (r - *m);
            }
            let heat: Vec<f64> = self.lh_rain.iter().map(|r| k * r).collect();
            self.air.set_zonal_heat(&heat);
        }
        // R5 loop: ISOTHERM_RHEAT=f,memory_days forces the damped mode with
        // the latent heating of the rain (Gill 1980), as the equivalent
        // temperature f τ L_v P g / (c_p p_s), with τ the damping time of
        // the interface of the damped mode (3 d).
        if let Some((f, memory)) = std::env::var("ISOTHERM_RHEAT").ok().and_then(|v| {
            let (a, b) = v.split_once(',')?;
            Some((a.parse::<f64>().ok()?, b.parse::<f64>().ok()? * DAY_S))
        }) {
            let p = &s.params;
            let tau = 3.0 * DAY_S;
            let k = f * tau * p.lv * s.gravity / (p.cp * s.atmosphere.surface_pressure_pa);
            let a = (s.dt / memory.max(s.dt)).min(1.0);
            for (m, r) in self.lh_rain.iter_mut().zip(&self.moisture.rain) {
                *m += a * (r - *m);
            }
            let heat: Vec<f64> = self.lh_rain.iter().map(|r| k * r).collect();
            self.air.set_mode_heat(&heat);
        }
        self.air.step(&self.grid, s, &self.lap);
        // R12 loop: ISOTHERM_QWIND=1 carries the vapor with the wind at the
        // height of the water vapor (Willeit et al. 2022; the flux of the
        // vapor peaks near 850 hPa, Peixoto and Oort 1992). 2: as 1, with
        // the convergence of the rain from the surface wind.
        let qwind = std::env::var("ISOTHERM_QWIND")
            .ok()
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or(0);
        // R13 loop: ISOTHERM_QTW=c adds the thermal wind of the vapor:
        // the flux of the vapor of the column W with the profile
        // exp(-z / H_q) under the wind u_s + Λ z is W (u_s + Λ H_q), with
        // the shear Λ = g / (f T) k × ∇T (Holton 2004, Eq. 3.30), times
        // 1 minus the share of the weak temperature gradient, where the
        // balance does not hold.
        let qtw: f64 = std::env::var("ISOTHERM_QTW")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        if qtw > 0.0 {
            let p = &s.params;
            let depth = p.transport_depth_m / p.humidity_depth_m;
            let base = if qwind > 0 {
                self.air.vapor_wind()
            } else {
                self.air.wind()
            };
            let t = &self.state.temperature;
            // ISOTHERM_QTW_Z=1: the gradient of the zonal mean by 5° band.
            let zonal = std::env::var("ISOTHERM_QTW_Z").is_ok_and(|v| v == "1");
            let mut zt = [[0.0f64; 2]; 36];
            if zonal {
                for i in 0..self.grid.len() {
                    let lat = self.grid.lat_lon(i).0.to_degrees();
                    let k = ((lat + 90.0) / 5.0).clamp(0.0, 35.0) as usize;
                    let a = self.grid.area(i);
                    zt[k][0] += a * t[i];
                    zt[k][1] += a;
                }
            }
            let zm: Vec<f64> = zt.iter().map(|z| z[0] / z[1].max(1e-30)).collect();
            for i in 0..self.grid.len() {
                let c = self.grid.center(i);
                let g = if zonal {
                    let lat = self.grid.lat_lon(i).0.to_degrees();
                    let x = ((lat + 87.5) / 5.0).clamp(0.0, 34.999);
                    let k = x.floor() as usize;
                    let dy = 5f64.to_radians() * s.radius_m;
                    let (_, north) = east_north(c);
                    crate::grid::scale(north, (zm[k + 1] - zm[k]) / dy)
                } else {
                    let mut g = [0.0; 3];
                    for (e, w) in self.grid.edges(i).iter().zip(self.grid.lsq(i)) {
                        g = crate::grid::add(
                            g,
                            crate::grid::scale(*w, t[e.neighbor as usize] - t[i]),
                        );
                    }
                    crate::ops::tangent_part(crate::grid::scale(g, 1.0 / s.radius_m), c)
                };
                let lat = self.grid.lat_lon(i).0;
                let f = 2.0 * s.omega * lat.sin();
                let taper = 1.0 - self.rain_share[i];
                let shear = if f.abs() > 1e-9 {
                    crate::grid::scale(crate::grid::cross(c, g), s.gravity / (f * t[i]))
                } else {
                    [0.0; 3]
                };
                let k = qtw * taper * p.humidity_depth_m / depth;
                self.qtw_wind[i] = crate::grid::add(base[i], crate::grid::scale(shear, k));
            }
            self.humidity.prepare(&self.grid, s, &self.qtw_wind);
        } else if qwind > 0 {
            self.humidity.prepare(&self.grid, s, self.air.vapor_wind());
            if qwind == 2 {
                self.humidity.set_divergence(&self.grid, s, self.air.wind());
            }
        } else {
            self.humidity.prepare(&self.grid, s, self.air.wind());
        }
        // R15 loop: ISOTHERM_AML=1 gives the sea cells an air temperature
        // from an advective mixed layer (Seager, Blumenthal and Kushnir
        // 1995): the surface wind carries it, the eddy diffusivity mixes it,
        // and it relaxes to the sea at the rate C_H |U| / h, with h the
        // boundary layer. Land and ice cells hold the cell temperature. The
        // rain of a sea cell saturates at this air temperature.
        let aml = aml_on();
        if aml {
            let wind = self.air.wind();
            let p = &s.params;
            let st = &self.state;
            let r = s.radius_m;
            if self.aml_t.len() != n {
                self.aml_t = st.temperature.clone();
            }
            for _ in 0..30 {
                for i in 0..n {
                    if s.land[i] || st.ice[i] > 0.0 {
                        self.aml_t[i] = st.temperature[i];
                        continue;
                    }
                    let lat = self.grid.lat_lon(i).0;
                    let k = self.eddy[usize::from(lat < 0.0)];
                    let area = self.grid.area(i) * r * r;
                    let speed = (dot(wind[i], wind[i]) + p.gust_m_s * p.gust_m_s).sqrt();
                    let lambda = p.exchange * speed / p.boundary_layer_m;
                    let (mut num, mut den) = (lambda * st.temperature[i], lambda);
                    for e in self.grid.edges(i) {
                        let j = e.neighbor as usize;
                        let u = crate::grid::scale(crate::grid::add(wind[i], wind[j]), 0.5);
                        let inflow = (-dot(u, e.normal)).max(0.0) * e.length * r / area;
                        let mix = k * e.length / (e.distance * area);
                        num += (inflow + mix) * self.aml_t[j];
                        den += inflow + mix;
                    }
                    self.aml_t[i] = num / den;
                }
            }
        }
        let wind = self.air.wind();
        let p = &s.params;
        let ps = s.atmosphere.surface_pressure_pa;
        let divergence = self.humidity.divergence();
        // The rain comes from the free troposphere. Near the equator, its
        // saturation takes the temperature of the deep convection within
        // the equatorial deformation radius of the band of the cell: the
        // mean sea-level temperature weighted by the rain of the step
        // before. With no rain, the mean is weighted by area.
        let mut sums = [[0.0; 4]; RAIN_BANDS];
        for (i, &k) in self.rain_band.iter().enumerate() {
            let a = self.grid.area(i);
            let t = self.state.temperature[i];
            let w = a * self.moisture.rain[i];
            let sum = &mut sums[usize::from(k)];
            sum[0] += w * t;
            sum[1] += w;
            sum[2] += a * t;
            sum[3] += a;
        }
        for (k, t) in self.rain_t.iter_mut().enumerate() {
            let mut near = [0.0; 4];
            for (sum, &f) in sums.iter().zip(&self.rain_kernel[k * RAIN_BANDS..]) {
                for (x, y) in near.iter_mut().zip(sum) {
                    *x += f * y;
                }
            }
            *t = if near[1] > 0.0 {
                near[0] / near[1]
            } else {
                near[2] / near[3]
            };
        }
        // R12 loop: the warm sector of the EIS cloud after Juckes (2000):
        // the free air follows the moist adiabat of surface air with the
        // mean moist static energy plus half its standard deviation, the
        // deviation a mixing length times the meridional gradient of the
        // zonal mean (Frierson et al. 2006).
        let mut warm_h = vec![0.0; RAIN_BANDS];
        if let Some(e) = eis_switch().filter(|e| e[5] > 0.0) {
            let mut sums = vec![[0.0; 2]; RAIN_BANDS];
            for (i, &k) in self.rain_band.iter().enumerate() {
                let a = self.grid.area(i);
                let t = self.state.temperature[i];
                let h = p.cp * t + p.lv * e[1] * saturation(t, ps).0;
                sums[usize::from(k)][0] += a * h;
                sums[usize::from(k)][1] += a;
            }
            let mean: Vec<f64> = sums.iter().map(|x| x[0] / x[1].max(1e-30)).collect();
            let dy = 2f64.to_radians() * s.radius_m;
            for k in 0..RAIN_BANDS {
                let (lo, hi) = (k.saturating_sub(1), (k + 1).min(RAIN_BANDS - 1));
                if sums[lo][1] > 0.0 && sums[hi][1] > 0.0 && hi > lo {
                    let grad = (mean[hi] - mean[lo]) / ((hi - lo) as f64 * dy);
                    warm_h[k] = 0.5 * e[5] * 1000.0 * grad.abs();
                }
            }
        }
        for i in 0..n {
            // The humidity of the cell is that of sea level, as its
            // temperature is.
            let q = water::humidity_at_height(
                self.moisture.humidity[i],
                s.height_m[i],
                s.humidity_scale_m,
            );
            let w = self.rain_share[i];
            let t = self.state.temperature[i];
            let band = self.rain_t[usize::from(self.rain_band[i])];
            let lift = s.lapse * s.height_m[i];
            let t_air = if aml && !s.land[i] && self.state.ice[i] <= 0.0 {
                self.aml_t[i]
            } else {
                t
            };
            let (qs, dqs) = saturation(w * band + (1.0 - w) * t_air - lift, ps);
            // The cloud keeps the temperature of the cell.
            let qs_cloud = saturation(t - lift, ps).0;
            // R9 loop: ISOTHERM_RCOL=1 takes the saturation of the column:
            // the water of the boundary layer, the share 1 - e^(-h/H_q) of
            // the column, saturates at the temperature of the cell, and that
            // of the free troposphere at the band temperature of the weak
            // temperature gradient (Sobel and Bretherton 2000). The share of
            // the rain follows the column relative humidity (Bretherton,
            // Peters and Back 2004).
            static RCOL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            let (qs, dqs) =
                if *RCOL.get_or_init(|| std::env::var("ISOTHERM_RCOL").is_ok_and(|v| v == "1")) {
                    let free = (-p.boundary_layer_m / s.humidity_scale_m).exp();
                    let (ql, dl) = saturation(t - lift, ps);
                    (
                        free * qs + (1.0 - free) * ql,
                        free * dqs + (1.0 - free) * dl,
                    )
                } else {
                    (qs, dqs)
                };
            let upslope = dot(wind[i], s.slope[i]);
            let qs = water::lifted_saturation(p, qs, dqs, upslope, s.lapse);
            let column = s.column(i);
            let supply = if self.mass_mode {
                // The water that the convergence of the wind brings to the
                // column: `−ρ_a H_t q ∇·v`, and the evaporation.
                let carried = column * p.transport_depth_m / p.humidity_depth_m;
                p.convergence_factor * carried * q * (-divergence[i]).max(0.0) + self.evap_prev[i]
            } else {
                self.supply[i]
            };
            // The air rises dry-adiabatically by `rain_lift_m` for the relative
            // humidity of the rain.
            let cooling = s.gravity / p.cp * p.rain_lift_m;
            let qs_top = qs * (-dqs / qs * cooling).exp();
            let precip = water::precipitation(p, q, qs, qs_top, supply, s.land[i], column, s.dt);
            let rise = upslope - p.boundary_layer_m * divergence[i];
            self.precip[i] = precip;
            self.dbg_r[i] = q / qs;
            {
                let r = (q / qs_top).max(0.0);
                let conv = supply.max(0.0) * (r / p.rain_max_humidity).min(1.0);
                let driz = if s.land[i] {
                    p.drizzle_rate * (q / qs).clamp(0.0, 1.0) * q.max(0.0) * column
                } else {
                    0.0
                };
                self.dbgw[i] = [
                    conv,
                    driz,
                    (precip - conv - driz).max(0.0),
                    q / qs,
                    q / qs_cloud,
                ];
            }
            self.moisture.rain[i] = precip;
            // R10 loop: ISOTHERM_SLW=1 takes the factor of the vertical
            // motion of Slingo (1987) for the cloud of the humidity: none in
            // sinking air, and a linear rise to the full cloud at the ascent
            // `cloud_speed` (Slingo's ω = −0.1 Pa/s). 2: the factor only by
            // the share of the weak temperature gradient, where the
            // subsidence dries the free troposphere (Sobel and Bretherton
            // 2000). 3: as 1, over the sea only.
            let slw = *SLW.get_or_init(|| {
                std::env::var("ISOTHERM_SLW")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0)
            });
            // R11 loop: ISOTHERM_STC=1 adds the synoptic vertical velocity
            // w_syn = c8 √K, c8 = 1e-3, to the rise of the cloud, as
            // w_eff = w + c_weff w_syn, c_weff = 0.25 (Willeit et al. 2022,
            // Eqs. A57, A63), with √K = A / c5 from the eddy diffusivity A
            // (Eq. A50). 2: the cloud of the humidity of their Eq. A62,
            // (0.47 + 0.5 tanh(200 s/m · w_eff)) r^1.5.
            let stc = *STC.get_or_init(|| {
                std::env::var("ISOTHERM_STC")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0)
            });
            let rise = if stc > 0 {
                let lat = self.grid.lat_lon(i).0.to_degrees();
                let root = self.eddy[usize::from(lat < 0.0)] * syn_shape(lat) / SYN_C5_M;
                // 3: the cloud of Eq. A62 with c_weff = 1 (tuned).
                rise + if stc == 3 { 1.0 } else { 0.25 } * 1.0e-3 * root
            } else {
                rise
            };
            self.cloud[i] = if stc >= 2 {
                let r = (q / qs_cloud).clamp(0.0, 1.0);
                ((0.47 + 0.5 * (200.0 * rise).tanh()).clamp(0.0, 1.0) * r.powf(1.5))
                    .max(water::convective_cloud(p, precip))
            } else if slw > 0 && !(slw == 3 && s.land[i]) {
                let critical =
                    p.cloud_humidity - p.cloud_humidity_shift * (rise / p.cloud_speed).tanh();
                let humid = ((q / qs_cloud - critical) / (1.0 - critical)).clamp(0.0, 1.0);
                let f = (rise / p.cloud_speed).clamp(0.0, 1.0);
                let f = if slw == 2 {
                    1.0 - w.clamp(0.0, 1.0) * (1.0 - f)
                } else {
                    f
                };
                (f * humid * humid).max(water::convective_cloud(p, precip))
            } else {
                water::cloud_cover(p, q / qs_cloud, rise, precip)
            };
            self.cloud_kind[i] =
                u8::from(water::convective_cloud(p, precip) >= self.cloud[i] && precip > 0.0);
            // R6 loop: ISOTHERM_LTS=max sets the low cloud of the sea from
            // the stability of the lower troposphere, θ700 − θ_s, at
            // 0.057 per K − 0.5573 (Klein and Hartmann 1993), up to `max`.
            // The free air follows the moist adiabat of the convection of
            // the band (weak temperature gradients, Sobel and Bretherton
            // 2000).
            // R12 loop: ISOTHERM_EIS=max,rh,blend,overlap,warm sets the low
            // cloud of the sea from the estimated inversion strength of
            // Wood and Bretherton (2006): EIS = LTS − Γ_m^850 (z700 − LCL)
            // (their Eqs. 4-6), and CF = 0.14 + 0.060 EIS (their Sect. 3),
            // up to `max`. The free air at 700 hPa is on the moist adiabat
            // of air at the relative humidity `rh` (Emanuel, Neelin and
            // Bretherton 1994), from the local air temperature plus `warm`
            // K (the warm sector, Juckes 2000; tuned), or with `blend` 1
            // from the band temperature of the weak temperature gradient by
            // its share. The LCL is 125 m/K (T − T_d), with T − T_d =
            // (100 − RH%)/5 K (Lawrence 2005). `overlap` 1 overlaps the low
            // cloud at random with the cloud of the humidity, 0 takes the
            // larger.
            if let (Some([max, rh, blend, overlap, warm, mix]), false) = (eis_switch(), s.land[i]) {
                let local = if mix > 0.0 {
                    // The temperature of air at `rh` with the moist static
                    // energy of the warm sector.
                    let h = p.cp * t
                        + p.lv * rh * saturation(t, ps).0
                        + warm_h[usize::from(self.rain_band[i])];
                    let mut x = t;
                    for _ in 0..6 {
                        let (q, dq) = saturation(x, ps);
                        x -= (p.cp * x + p.lv * rh * q - h) / (p.cp + p.lv * rh * dq);
                    }
                    x
                } else {
                    t + warm
                };
                let t0 = if blend > 0.0 {
                    w * band + (1.0 - w) * local
                } else {
                    local
                };
                let start = moist_start(t0, rh, ps, p.cp, p.lv);
                let ra = p.gas_constant;
                let top = 70_000.0_f64.min(ps);
                let t700 = theta_700(start, ps, ra, p.cp, p.lv) * (top / 100_000.0).powf(ra / p.cp);
                let theta_s = t * (100_000.0 / ps).powf(ra / p.cp);
                let lts = t700 * (100_000.0 / top).powf(ra / p.cp) - theta_s;
                let g = s.gravity;
                let z700 = ra * t / g * (ps / top).ln();
                let rh0 = (q / qs_cloud).clamp(0.0, 1.0);
                let lcl = 125.0 * (100.0 - 100.0 * rh0) / 5.0;
                let tm = 0.5 * (t + t700);
                let qm = saturation(tm, 85_000.0).0;
                let rv = ra / 0.622;
                let gamma = g / p.cp
                    * (1.0
                        - (1.0 + p.lv * qm / (ra * tm))
                            / (1.0 + p.lv * p.lv * qm / (p.cp * rv * tm * tm)));
                let eis = lts - gamma * (z700 - lcl).max(0.0);
                let low = (0.14 + 0.060 * eis).clamp(0.0, max);
                let c = self.cloud[i];
                let total = if overlap > 1.0 {
                    w * c.max(low) + (1.0 - w) * (1.0 - (1.0 - c) * (1.0 - low))
                } else if overlap > 0.0 {
                    1.0 - (1.0 - c) * (1.0 - low)
                } else {
                    c.max(low)
                };
                if low > c {
                    self.cloud_kind[i] = 2;
                }
                self.cloud[i] = total;
                let lat = self.grid.lat_lon(i).0.to_degrees();
                let d = &mut self.dbgeis[((lat + 90.0) / 10.0).clamp(0.0, 17.0) as usize];
                let a = self.grid.area(i);
                d[0] += a;
                d[1] += a * eis;
                d[2] += a * low;
                d[3] += a * total;
            } else if let (Some(max), false) = (self.lts, s.land[i]) {
                // R10 loop: ISOTHERM_LTS_RH=r starts the moist adiabat
                // from the moist static energy of air at the relative
                // humidity r, not from saturated air: the free troposphere
                // follows the moist adiabat of the subcloud layer (Emanuel,
                // Neelin and Bretherton 1994).
                let start = match *LTS_RH.get_or_init(|| {
                    std::env::var("ISOTHERM_LTS_RH")
                        .ok()
                        .and_then(|v| v.parse().ok())
                }) {
                    Some(r) => {
                        let h = p.cp * band + p.lv * r * saturation(band, ps).0;
                        let mut x = band;
                        for _ in 0..6 {
                            let (q, dq) = saturation(x, ps);
                            x -= (p.cp * x + p.lv * q - h) / (p.cp + p.lv * dq);
                        }
                        x
                    }
                    None => band,
                };
                let theta = theta_700(start, ps, p.gas_constant, p.cp, p.lv);
                let theta_s = t * (100_000.0 / ps).powf(p.gas_constant / p.cp);
                let low = (0.057 * (theta - theta_s) - 0.5573).clamp(0.0, max);
                if low > self.cloud[i] {
                    self.cloud_kind[i] = 2;
                }
                self.cloud[i] = self.cloud[i].max(low);
            }
        }
    }

    /// R11 loop: ISOTHERM_GMS=floor,cut adds the energy that the divergent
    /// circulation carries, by the gross moist stability (Neelin and Held
    /// 1987; the QTCM of Neelin and Zeng 2000). The column gains
    /// ρ H_b D M, with D the divergence of the wind of the boundary layer of
    /// depth H_b: it gains in sinking air (D > 0) and loses in rising air.
    /// M = M_s − M_q = h_top − (c_p T + L_v q): the outflow at the top has
    /// the moist static energy of the convection of the band, on the moist
    /// adiabat of the band temperature of the weak temperature gradient at
    /// the reference relative humidity (Emanuel, Neelin and Bretherton
    /// 1994). The latent heat of the model is released where the water
    /// evaporates, so M_q = L_v q is the latent heat that the divergence of
    /// the boundary layer carries. M is at least `floor` M_s (tuned). The
    /// global mean is removed, so the heat is conserved. The MSE diffusion
    /// is cut by `cut` times the share of the weak temperature gradient, in
    /// flux form, where the divergent circulation carries the heat.
    fn divergent_energy(&mut self) {
        let Some((floor, cut, closure)) = *GMS.get_or_init(|| {
            let v = std::env::var("ISOTHERM_GMS").ok()?;
            let x: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
            Some((
                *x.first()?,
                x.get(1).copied().unwrap_or(0.0),
                x.get(2).copied().unwrap_or(0.0),
            ))
        }) else {
            return;
        };
        let n = self.grid.len();
        let s = &self.setup;
        let p = &s.params;
        let ps = s.atmosphere.surface_pressure_pa;
        let divergence = self.humidity.divergence();
        // ISOTHERM_GMS_D=1: the divergence of the deep circulation from the
        // balance of the weak temperature gradient (Sobel and Bretherton
        // 2000): ρ H_b M_s D = L_v (P̄ − P), times the share of the weak
        // temperature gradient, with P̄ the mean rain within the equatorial
        // deformation radius. Rainy columns rise, dry ones sink, and the
        // divergence of each band sums to zero.
        // ISOTHERM_GMS_D=2: the share is √w, a deformation radius √2 times
        // wider, to reach the edge of the Hadley cell (tuned).
        let deep_mode = *GMS_D.get_or_init(|| {
            std::env::var("ISOTHERM_GMS_D")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0)
        });
        let deep = deep_mode > 0;
        let mut mean_rain = vec![0.0; RAIN_BANDS];
        if deep {
            let mut sums = [[0.0; 2]; RAIN_BANDS];
            for (i, &k) in self.rain_band.iter().enumerate() {
                let a = self.grid.area(i);
                sums[usize::from(k)][0] += a * self.lh_rain[i];
                sums[usize::from(k)][1] += a;
            }
            for (k, m) in mean_rain.iter_mut().enumerate() {
                let mut near = [0.0; 2];
                for (sum, &f) in sums.iter().zip(&self.rain_kernel[k * RAIN_BANDS..]) {
                    near[0] += f * sum[0];
                    near[1] += f * sum[1];
                }
                *m = near[0] / near[1].max(1e-30);
            }
        }
        let (mut sum, mut area) = (0.0, 0.0);
        for i in 0..n {
            let k = usize::from(self.rain_band[i]);
            let band = self.rain_t[k];
            let h_top = p.cp * band + p.lv * p.relative_humidity * saturation(band, ps).0;
            let t = self.state.temperature[i];
            let m_s = h_top - p.cp * t;
            let m = (m_s - p.lv * self.moisture.humidity[i]).max(floor * m_s.max(0.0));
            let f = if deep {
                let w = self.rain_share[i].clamp(0.0, 1.0);
                let w = if deep_mode == 2 { w.sqrt() } else { w };
                w * p.lv * (mean_rain[k] - self.lh_rain[i]) * m / m_s.max(1.0)
            } else {
                s.air_density * p.boundary_layer_m * divergence[i] * m
            };
            self.e_gms[i] = f;
            sum += f * self.grid.area(i);
            area += self.grid.area(i);
        }
        let mean = sum / area;
        let mut gross = 0.0;
        if closure > 0.0 {
            // The overturning is closed: the energy that the sinking columns
            // gain is the energy that the rising columns lose. The branch
            // with the smaller sum is scaled to the other one.
            let (mut gain, mut loss) = (0.0, 0.0);
            for i in 0..n {
                let f = self.e_gms[i] * self.grid.area(i);
                if f > 0.0 { gain += f } else { loss -= f }
            }
            let (up, down) = if gain > loss {
                (1.0, gain / loss.max(1e-30))
            } else {
                (loss / gain.max(1e-30), 1.0)
            };
            for i in 0..n {
                let f = &mut self.e_gms[i];
                *f *= if *f > 0.0 { up } else { down };
                gross += f.abs() * self.grid.area(i);
            }
            self.gms_fix[0] += up.max(down) - 1.0;
        } else {
            for i in 0..n {
                self.e_gms[i] -= mean;
                gross += self.e_gms[i].abs() * self.grid.area(i);
            }
            self.gms_fix[0] += mean.abs();
        }
        if cut > 0.0 {
            // −c ∇·(w ∇h) in flux form, with w on each face the mean of the
            // shares of its cells.
            let st = self.solver.stencil();
            let (cols, weights, class) = (st.columns(), st.weights(), st.class());
            let mut out = vec![0.0; n];
            let mut fsum = 0.0;
            for i in 0..n {
                let c = &cols[i];
                let f = st.factor_of(class[i]);
                let mut x = 0.0;
                for k in 1..crate::ops::STENCIL_WIDTH {
                    let j = c[k] as usize;
                    if j == i || c[k] == u32::MAX {
                        continue;
                    }
                    let w = 0.5 * (self.rain_share[i] + self.rain_share[j]).clamp(0.0, 2.0);
                    x += weights[i][k] * f * w * (self.h[j] - self.h[i]);
                }
                out[i] = -cut * s.diffusion * x;
                fsum += out[i] * self.grid.area(i);
            }
            let fm = fsum / area;
            for i in 0..n {
                self.e_gms[i] += out[i] - fm;
            }
            self.gms_fix[2] += fm.abs();
        }
        for i in 0..n {
            self.rhs[i] += self.e_gms[i];
            let lat = self.grid.lat_lon(i).0.to_degrees();
            let k = (((lat + 90.0) / 5.0) as usize).min(35);
            self.aht[k] += self.e_gms[i] * self.grid.area(i) * s.radius_m * s.radius_m;
        }
        self.gms_fix[1] += gross / area;
    }

    /// Advances the run by one step.
    #[allow(clippy::needless_range_loop)]
    pub fn step(&mut self) {
        let n = self.grid.len();
        let dt = self.setup.dt;
        let t0 = self.ledger.step as f64 * dt;
        insolation(&self.setup.sky, &self.grid, t0, dt, &mut self.sun);
        self.start_water();
        let s = &self.setup;
        let st = &mut self.state;
        let p = s.params.clone();
        let ps = s.atmosphere.surface_pressure_pa;
        let (mut absorbed, mut outgoing) = (0.0, 0.0);
        let mut clear = [0.0; 3];
        // R7 loop: ISOTHERM_IR_FT=1 (with ISOTHERM_IR_COL) makes the free
        // air moist where it rains: the column relative humidity
        // r(P) = 0.522 + ln(P) / 11.4, P in mm/day (Bretherton, Peters and
        // Back 2004), against r of the global mean rain, times the
        // relative humidity of tier 1.
        static IR_FT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let ir_ft = *IR_FT.get_or_init(|| std::env::var("ISOTHERM_IR_FT").is_ok_and(|v| v == "1"));
        let column_rh = |rain: f64| (0.522 + (rain * DAY_S).max(0.01).ln() / 11.4).clamp(0.1, 1.0);
        let ft_ref = if ir_ft {
            let (mut sum, mut area) = (0.0, 0.0);
            for i in 0..n {
                sum += self.lh_rain[i] * self.grid.area(i);
                area += self.grid.area(i);
            }
            column_rh(sum / area)
        } else {
            1.0
        };
        if self.cre_wtg {
            // Each band gives its sum to the bands within the deformation
            // radius, in proportion to their area and the kernel, so the
            // heating is conserved.
            let mut area = vec![0.0; RAIN_BANDS];
            for (i, &k) in self.rain_band.iter().enumerate() {
                area[usize::from(k)] += self.grid.area(i);
            }
            self.cre_band.iter_mut().for_each(|x| *x = 0.0);
            for j in 0..RAIN_BANDS {
                let w: f64 = (0..RAIN_BANDS)
                    .map(|k| self.rain_kernel[k * RAIN_BANDS + j] * area[k])
                    .sum();
                if w > 0.0 && self.cre_sum[j] != 0.0 {
                    for k in 0..RAIN_BANDS {
                        self.cre_band[k] +=
                            self.cre_sum[j] * self.rain_kernel[k * RAIN_BANDS + j] / w;
                    }
                }
            }
            self.cre_sum.iter_mut().for_each(|x| *x = 0.0);
        }
        // R12 loop: ISOTHERM_DSE_W=1 spreads the heat of the rain over the
        // equatorial deformation radius by the share of the weak
        // temperature gradient (Sobel and Bretherton 2000).
        let mut band_rain = vec![0.0; RAIN_BANDS];
        if std::env::var("ISOTHERM_DSE_W").is_ok() {
            let mut sums = vec![[0.0; 2]; RAIN_BANDS];
            for (i, &k) in self.rain_band.iter().enumerate() {
                let a = self.grid.area(i);
                sums[usize::from(k)][0] += a * self.precip[i];
                sums[usize::from(k)][1] += a;
            }
            for (k, r) in band_rain.iter_mut().enumerate() {
                let mut x = [0.0; 2];
                for (sum, &f) in sums.iter().zip(&self.rain_kernel[k * RAIN_BANDS..]) {
                    x[0] += f * sum[0];
                    x[1] += f * sum[1];
                }
                *r = x[0] / x[1].max(1e-30);
            }
        }
        let spread = std::env::var("ISOTHERM_DSE_W").is_ok();
        for i in 0..n {
            let t = st.temperature[i];
            // The outgoing infrared comes from the free air above the cell.
            let ts = t - s.lapse * s.height_m[i];
            let ice = st.ice[i];
            let cloud = self.cloud[i];
            // The infrared takes the humidity of the model at the height of
            // the cell.
            let q = water::humidity_at_height(
                self.moisture.humidity[i],
                s.height_m[i],
                s.humidity_scale_m,
            );
            // R7 loop: ISOTHERM_IR_COL=h (m): the model humidity holds only
            // below the top of the boundary layer h, the share
            // 1 − exp(−h / H_q) of the column water of an exponential
            // profile. The free air above keeps the fixed relative humidity
            // of tier 1 (Manabe and Wetherald 1967).
            let ir_rh = infrared_humidity(q, ts, ps);
            let ir_rh = match self.ir_col {
                Some(h) => {
                    let f = 1.0 - (-h / s.humidity_scale_m).exp();
                    let free = if ir_ft {
                        (p.relative_humidity * column_rh(self.lh_rain[i]) / ft_ref).min(1.0)
                    } else {
                        p.relative_humidity
                    };
                    f * ir_rh + (1.0 - f) * free
                }
                None => ir_rh,
            };
            let lw = s.longwave_at(ir_rh);
            let optics = s.optics(st, i, cloud, self.moisture.canopy[i]);
            let albedo = optics.albedo;
            // R7 loop: ISOTHERM_CTOP=t_anvil,z_low gives each kind of
            // cloud its top: the convective cloud at the fixed anvil
            // temperature t_anvil (Hartmann and Larson 2002), the cloud of
            // the stability at the inversion z_low, in m (Wood 2012), the
            // cloud of the humidity at cloud_top_m.
            // With ISOTHERM_CRE_WTG=1 the anvil keeps the infrared of the
            // cloud at cloud_top_m over its cell, and its extra heating goes
            // to the air of the band, within the equatorial deformation
            // radius, as the weak temperature gradient spreads the heating
            // of the free troposphere (Sobel and Bretherton 2000).
            let band_k = usize::from(self.rain_band[i]);
            let mut toa = None;
            let (olr, dolr) = match (self.ctop, self.cloud_kind[i]) {
                (Some((anvil, _)), 1) => {
                    let tc = ts - s.lapse * p.cloud_top_m;
                    if anvil < tc {
                        let top = lw.cloudy_olr_top(ts, cloud, anvil, 0.0);
                        if self.cre_wtg {
                            let mid = lw.cloudy_olr(ts, cloud);
                            self.cre_sum[band_k] += (mid.0 - top.0) * self.grid.area(i);
                            toa = Some(top.0);
                            mid
                        } else {
                            top
                        }
                    } else {
                        lw.cloudy_olr(ts, cloud)
                    }
                }
                (Some((_, low)), 2) => lw.cloudy_olr_top(ts, cloud, ts - s.lapse * low, 1.0),
                _ => lw.cloudy_olr(ts, cloud),
            };
            let olr_toa = toa.unwrap_or(olr);
            let olr = if self.cre_wtg {
                olr - self.cre_band[band_k]
            } else {
                olr
            };
            let area = self.grid.area(i);
            absorbed += self.sun[i] * (1.0 - albedo) * area;
            outgoing += olr_toa * area;
            // The clear sky also opens the window of the surface below.
            let clear_albedo = s.optics(st, i, 0.0, self.moisture.canopy[i]).albedo;
            clear[0] += self.sun[i] * area;
            clear[1] += self.sun[i] * (1.0 - clear_albedo) * area;
            clear[2] += (lw.cloudy_olr(ts, 0.0).0 - olr_toa) * area;
            let zb = (((self.grid.lat_lon(i).0.to_degrees() + 90.0) / 10.0) as usize).min(17);
            {
                let z = &mut self.zrad[zb];
                for (x, v) in z.iter_mut().zip([
                    1.0,
                    self.sun[i],
                    self.sun[i] * (1.0 - albedo),
                    self.sun[i] * (1.0 - clear_albedo),
                    olr_toa,
                    lw.cloudy_olr(ts, 0.0).0,
                    cloud,
                    ice,
                    if s.land[i] { 1.0 } else { 0.0 },
                ]) {
                    *x += v * area;
                }
            }
            let (qs, dqs) = saturation(t, ps);
            // R5 loop: ISOTHERM_MSE_Q takes the humidity of the model in
            // the moist static energy h = cp T + Lv q of the diffusion
            // (Frierson et al. 2007): 1 with q held in the step, 2 with the
            // relative humidity of the model held, 3 as 2 over land only.
            static MSE_Q: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
            let mode = *MSE_Q.get_or_init(|| {
                std::env::var("ISOTHERM_MSE_Q")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0)
            });
            let q_air = self.moisture.humidity[i];
            let r = (q_air / qs.max(1e-12)).clamp(0.0, 1.0);
            match mode {
                1 => {
                    self.h[i] = p.cp * t + p.lv * q_air;
                    self.dh[i] = p.cp;
                }
                2 => {
                    self.h[i] = p.cp * t + p.lv * r * qs;
                    self.dh[i] = p.cp + p.lv * r * dqs;
                }
                4 => {
                    // The relative humidity of the model, at most the
                    // reference value.
                    let r = r.min(p.relative_humidity);
                    self.h[i] = p.cp * t + p.lv * r * qs;
                    self.dh[i] = p.cp + p.lv * r * dqs;
                }
                // R12 loop: 5 as 4 over land only.
                5 if s.land[i] => {
                    let r = r.min(p.relative_humidity);
                    self.h[i] = p.cp * t + p.lv * r * qs;
                    self.dh[i] = p.cp + p.lv * r * dqs;
                }
                3 if s.land[i] => {
                    self.h[i] = p.cp * t + p.lv * r * qs;
                    self.dh[i] = p.cp + p.lv * r * dqs;
                }
                _ => {
                    self.h[i] = p.cp * t + p.lv * p.relative_humidity * qs;
                    self.dh[i] = p.cp + p.lv * p.relative_humidity * dqs;
                }
            }
            // R12 loop: ISOTHERM_DSE=f diffuses the dry static energy f cp T
            // and releases the latent heat where the rain falls, as the
            // energy-moisture balance model of Fanning and Weaver (1996)
            // and Weaver et al. (2001): the air gains L_v (P − E).
            let dse = *DSE.get_or_init(|| {
                std::env::var("ISOTHERM_DSE")
                    .ok()
                    .and_then(|v| v.parse().ok())
            });
            if let Some(f) = dse {
                self.h[i] = f * p.cp * t;
                self.dh[i] = f * p.cp;
            }
            // R12 loop: ISOTHERM_MSE_SOIL=b0 limits the latent part of the
            // h of a land cell by the evaporation efficiency of the bucket,
            // β = b0 + (1 − b0) wetness (Manabe 1969): a dry ground holds
            // dry air.
            static MSE_SOIL: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
            if let (Some(b0), true) = (
                *MSE_SOIL.get_or_init(|| {
                    std::env::var("ISOTHERM_MSE_SOIL")
                        .ok()
                        .and_then(|v| v.parse().ok())
                }),
                s.land[i],
            ) {
                let beta = b0 + (1.0 - b0) * water::wetness(&p, self.moisture.soil[i]);
                let r = p.relative_humidity * beta;
                self.h[i] = p.cp * t + p.lv * r * qs;
                self.dh[i] = p.cp + p.lv * r * dqs;
            }
            // The ground and the floes have their own balance, so only open
            // water adds to the heat capacity of the air.
            let surface = if s.land[i] || ice > 0.0 {
                0.0
            } else {
                p.ocean_capacity
            };
            let mut net = self.sun[i] * (1.0 - albedo) - olr;
            self.e_asr[i] = self.sun[i] * (1.0 - albedo);
            self.e_olr[i] = olr;
            self.e_t0[i] = t;
            self.e_ground[i] = 0.0;
            let mut diag = (s.air_capacity + surface) / dt + dolr;
            self.surface_light[i] = self.sun[i] * optics.sea;
            if s.land[i] {
                // The ground takes its share of the light and gives heat to
                // the air. Its balance is solved for each cell and folded
                // into the balance of the air.
                let to_ground = self.sun[i] * optics.ground;
                let tg = st.ground[i];
                self.surface_light[i] = to_ground;
                let wetness = s.ground_wetness * water::wetness(&p, self.moisture.soil[i]);
                // The latent heat takes the humidity of the model, so the
                // ground pays for the water that it gives to the air.
                let q = water::humidity_at_height(
                    self.moisture.humidity[i],
                    s.height_m[i],
                    s.humidity_scale_m,
                );
                // The latent heat of the ground is at most the equilibrium
                // evaporation of the light that the ground absorbs.
                let most = water::equilibrium_evaporation(&p, saturation(ts, ps).1, to_ground);
                self.ground_most[i] = most;
                let (flux, fg, fa) =
                    s.ground_flux_with(&lw, tg, ts, wetness, cloud, q, p.lv * most);
                let (w, wg, wa) = s.window_at(&lw, tg, ts, cloud);
                let a = p.land_capacity / dt + fg + wg;
                let rg = to_ground - flux - w;
                net += flux - to_ground + fg * rg / a;
                diag += -fa + fg * (fa + wa) / a;
                outgoing += w * area;
                self.zrad[zb][9] += w * area;
                self.e_olr[i] += w;
                self.e_ground[i] = to_ground;
                clear[2] += (s.window_at(&lw, tg, ts, 0.0).0 - w) * area;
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
                self.surface_light[i] = a * light + (1.0 - a) * self.sun[i] * optics.sea;
                let (flux, fg, fa) = s.ground_flux_at(&lw, tsurf, ts, 1.0, cloud);
                let (w, wg, wa) = s.window_at(&lw, tsurf, ts, cloud);
                let ai = k + fg + wg;
                let ri = light + k * (p.freezing_k - tsurf) - flux - w;
                if tsurf + ri / ai >= p.melting_k {
                    // A melting surface stays at the melting point.
                    let (flux, _, fa) = s.ground_flux_at(&lw, p.melting_k, ts, 1.0, cloud);
                    let (w, _, wa) = s.window_at(&lw, p.melting_k, ts, cloud);
                    net += a * flux;
                    diag -= a * fa;
                    outgoing += a * w * area;
                    self.zrad[zb][9] += a * w * area;
                    clear[2] += a * (s.window_at(&lw, p.melting_k, ts, 0.0).0 - w) * area;
                    self.ground_a[i] = f64::INFINITY;
                    self.ground_r[i] = flux + w;
                    self.ground_f[i] = fa + wa;
                } else {
                    net += a * (flux + fg * ri / ai);
                    diag += a * (-fa + fg * (fa + wa) / ai);
                    outgoing += a * w * area;
                    self.zrad[zb][9] += a * w * area;
                    clear[2] += a * (s.window_at(&lw, tsurf, ts, 0.0).0 - w) * area;
                    self.ground_a[i] = ai;
                    self.ground_r[i] = ri;
                    self.ground_f[i] = fa + wa;
                }
                net -= a * light;
                // The open water between the floes stays at the freezing
                // point. It takes its share of the light and gives heat to
                // the air.
                let water = self.sun[i] * optics.sea;
                let (flux, _, fa) = s.ground_flux_at(&lw, p.freezing_k, ts, 1.0, cloud);
                let (w, _, wa) = s.window_at(&lw, p.freezing_k, ts, cloud);
                net += (1.0 - a) * (flux - water);
                diag -= (1.0 - a) * fa;
                outgoing += (1.0 - a) * w * area;
                self.zrad[zb][9] += (1.0 - a) * w * area;
                clear[2] += (1.0 - a) * (s.window_at(&lw, p.freezing_k, ts, 0.0).0 - w) * area;
                self.lead_q[i] = (1.0 - a) * (flux + w - water);
                self.lead_dq[i] = (1.0 - a) * (fa + wa);
            }
            if dse.is_some() {
                let rain = if spread {
                    let w = self.rain_share[i];
                    w * band_rain[usize::from(self.rain_band[i])] + (1.0 - w) * self.precip[i]
                } else {
                    self.precip[i]
                };
                // The evaporation of the step before, in kg/(m² s).
                net += p.lv * (rain - self.evap_prev[i]);
            }
            self.diag[i] = diag;
            self.rhs[i] = net;
        }
        self.divergent_energy();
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
        // R5 loop: the heat that the diffusion of the air brings to each
        // 5° band, in W, for the heat transport of the air.
        {
            let hn: Vec<f64> = (0..n)
                .map(|i| self.h[i] + self.dh[i] * self.delta[i])
                .collect();
            let mut lap = vec![0.0; n];
            self.solver.stencil().apply(&hn, &mut lap);
            let r2 = s.radius_m * s.radius_m;
            for i in 0..n {
                let lat = self.grid.lat_lon(i).0.to_degrees();
                let k = (((lat + 90.0) / 5.0) as usize).min(35);
                self.aht[k] += s.diffusion * lap[i] * self.grid.area(i) * r2;
                self.aht_parts[0] += s.diffusion * lap[i] * self.grid.area(i) * r2;
            }
        }
        let latent = p.ice_density * p.fusion;
        let wind = self.air.wind();
        let layer_u = self.air.layer_u();
        let eady_wind: f64 = std::env::var("ISOTHERM_EADY_WIND")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        // R16 loop: ISOTHERM_SEA_DT=h. The cell temperature of a sea cell
        // is that of the air, and the sea under it is warmer by the steady
        // balance of the advective mixed layer of depth h (Seager,
        // Blumenthal and Kushnir 1995): 0 = -u.grad Ta + div(K grad Ta) +
        // (C_E |U| / h) (SST - Ta), so SST - Ta = -(the advection and the
        // eddy mixing of Ta) h / (C_E |U|). Cold-air outbreaks evaporate
        // more, and warm advection less.
        let sea_dt_h: f64 = std::env::var("ISOTHERM_SEA_DT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        if self.sea_dt.len() != n {
            self.sea_dt = vec![0.0; n];
        }
        if sea_dt_h > 0.0 {
            let r = s.radius_m;
            for i in 0..n {
                self.sea_dt[i] = 0.0;
                if s.land[i] || st.ice[i] > 0.0 {
                    continue;
                }
                let lat = self.grid.lat_lon(i).0;
                let k = self.eddy[usize::from(lat < 0.0)];
                let area = self.grid.area(i) * r * r;
                let ti = st.temperature[i];
                let mut heat = 0.0;
                for e in self.grid.edges(i) {
                    let j = e.neighbor as usize;
                    let u = crate::grid::scale(crate::grid::add(wind[i], wind[j]), 0.5);
                    let inflow = (-dot(u, e.normal)).max(0.0) * e.length * r / area;
                    let mix = k * e.length / (e.distance * area);
                    heat += (inflow + mix) * (st.temperature[j] - ti);
                }
                self.sea_dt[i] = heat;
            }
        }
        let mo = &mut self.moisture;
        for i in 0..n {
            let mut t = st.temperature[i] + self.delta[i];
            let precip = self.precip[i];
            let mut speed = dot(wind[i], wind[i]).sqrt();
            if eady_wind > 0.0 {
                // R15 loop: the speed of the synoptic eddies is the Eady
                // growth rate 0.31 f (u1 - u2) / (N H) (Eady 1949; Lindzen
                // and Farrell 1980) times the mixing length L (Prandtl;
                // Held and Larichev 1996). With N H / f = L_R, that is
                // 0.31 (u1 - u2) L / L_R, and L / L_R = min(1, 1.6 |f| / f45)
                // as in the zonal model. It replaces the synoptic wind of
                // Willeit et al. (2022).
                let lat = self.grid.lat_lon(i).0;
                let [u1, u2] = layer_u[i];
                let f = 2.0 * s.omega * lat.sin();
                let shear = ((u1 - u2) * (f * lat).signum()).max(0.0);
                let ratio = (1.6 * f.abs() / (std::f64::consts::SQRT_2 * s.omega.abs())).min(1.0);
                let u = eady_wind * 0.31 * shear * ratio;
                speed = (speed * speed + u * u).sqrt();
            } else if self.usyn_on {
                // The synoptic wind U_syn = c7 √K adds to the wind of the
                // surface fluxes (Willeit et al. 2022, Eqs. A56, A58).
                let lat = self.grid.lat_lon(i).0.to_degrees();
                let root = self.eddy[usize::from(lat < 0.0)] * syn_shape(lat) / SYN_C5_M;
                let u = SYN_C7 * root;
                speed = (speed * speed + u * u).sqrt();
            }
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
                    *snow = at_most(*snow + dt * precip * p.snow_share(air), p.max_snow_kg);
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
                        a = zero_or_bad(a);
                        st.snow[i * SNOW_BANDS] = zero_or_bad(st.snow[i * SNOW_BANDS]);
                        t = p.freezing_k + left / (s.air_capacity + p.ocean_capacity);
                    } else {
                        let lo = (ice / p.new_ice_m).min(1e-3);
                        a = at_least(at_most(at_least(a, lo), p.max_ice_fraction), 1e-3);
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
                let mut sst = if ice > 0.0 { p.freezing_k } else { t };
                if sea_dt_h > 0.0 && ice <= 0.0 {
                    let full = (speed * speed + p.gust_m_s * p.gust_m_s).sqrt();
                    let dtsea = -self.sea_dt[i] * sea_dt_h / (p.exchange * full);
                    self.sea_dt[i] = dtsea;
                    sst += dtsea;
                }
                if self.dbg_speed.len() != n {
                    self.dbg_speed = vec![0.0; n];
                }
                self.dbg_speed[i] = (speed * speed + p.gust_m_s * p.gust_m_s).sqrt();
                let rate = water::evaporation_rate(&p, speed, 1.0 - a, s.evaporation_factor);
                let qs = saturation(sst, ps).0;
                let q = mo.humidity[i];
                (mo.humidity[i], self.evap[i]) =
                    water::column_step(q, qs, rate, precip, s.column(i), dt);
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
                let rate = water::ground_evaporation_rate(
                    &p,
                    s.ground_wetness,
                    beta,
                    s.evaporation_factor,
                    s.column(i),
                );
                // The ground meets the humidity at its height, `f q`, so
                // the step of `q` takes `a f` and `q_s / f`.
                let f = water::humidity_at_height(1.0, s.height_m[i], s.humidity_scale_m);
                let qs = saturation(tg, ps).0;
                let q = mo.humidity[i];
                let (mut next, mut evaporation) =
                    water::column_step(q, qs / f, rate * f, precip, s.column(i), dt);
                // The evaporation is at most the equilibrium evaporation of
                // the light that the ground absorbs, and at most the water
                // of the soil.
                let most = self.ground_most[i];
                if evaporation > most || dt * evaporation > soil + inflow {
                    evaporation = most.min((soil + inflow) / dt);
                    next = q + dt * (evaporation - precip) / s.column(i);
                }
                mo.humidity[i] = next.max(0.0);
                self.evap[i] = evaporation;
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
        self.e_adv.copy_from_slice(&self.state.temperature);
        self.transport_heat();
        for i in 0..n {
            self.e_adv[i] =
                self.capacity[i] * (self.state.temperature[i] - self.e_adv[i]) / self.setup.dt;
            self.aht_parts[1] +=
                self.e_adv[i] * self.grid.area(i) * self.setup.radius_m * self.setup.radius_m;
            let lat = self.grid.lat_lon(i).0.to_degrees();
            let k = (((lat + 90.0) / 5.0) as usize).min(35);
            self.aht[k] +=
                self.e_adv[i] * self.grid.area(i) * self.setup.radius_m * self.setup.radius_m;
        }
        self.transport_ocean_heat();
        self.bound_sea_evaporation();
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
        let qscreen = std::env::var("ISOTHERM_QSCREEN").is_ok_and(|v| v == "1");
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
            out_q[i] = water::humidity_at_height(mo.humidity[i], s.height_m[i], s.humidity_scale_m)
                * 1000.0;
            // R8 loop: ISOTHERM_QSCREEN=1 gives the humidity 2 m above the
            // ground the same profile of the surface layer as the screen
            // temperature: the share 1 − w of the surface humidity
            // `q + E r_a / ρ_a`, with the resistance of the air
            // `r_a = ρ_a c_p / k_g` (Geleyn 1988; ECMWF IFS Part IV, the
            // 2 m humidity from the profile functions of the temperature).
            if qscreen && s.land[i] && self.evap[i] > 0.0 {
                let r_a = s.air_density * p.cp / p.ground_exchange;
                out_q[i] += (1.0 - p.screen_weight) * self.evap[i] * r_a / s.air_density * 1000.0;
            }
            out_veg[i] = if s.land[i] {
                water::vegetation_cover(&p, mo.lai[i])
            } else {
                0.0
            };
            self.precip[i] *= DAY_S;
            self.evap[i] *= DAY_S;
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
        if self.log_transport && (self.ledger.step + 1).is_multiple_of(u64::from(STEPS_PER_YEAR)) {
            eprintln!(
                "year {}: {}",
                (self.ledger.step + 1) / u64::from(STEPS_PER_YEAR),
                self.advection.take_log()
            );
        }
        if (self.ledger.step + 1).is_multiple_of(u64::from(STEPS_PER_MONTH)) {
            self.circulation
                .month_end_from(&self.grid, s, &self.ledger.means);
            self.humidity.month_end(&self.grid, s, &self.ledger.means);
            if std::env::var("ISOTHERM_DSE").is_ok() {
                let st = &self.state;
                let (mut lo, mut hi) = ((f64::INFINITY, 0), (f64::NEG_INFINITY, 0));
                for i in 0..self.grid.len() {
                    let t = st.temperature[i];
                    if t < lo.0 || t.is_nan() {
                        lo = (t, i);
                    }
                    if t > hi.0 {
                        hi = (t, i);
                    }
                }
                let pm = self.precip.iter().cloned().fold(0.0, f64::max) * DAY_S;
                let em = self.evap.iter().cloned().fold(0.0, f64::max) * DAY_S;
                eprintln!(
                    "dbgdse T min {:.1} at {:?} max {:.1} at {:?} land {} P max {:.1} E max {:.1}",
                    lo.0,
                    self.grid.lat_lon(lo.1),
                    hi.0,
                    self.grid.lat_lon(hi.1),
                    s.land[hi.1],
                    pm,
                    em
                );
            }
        }
        self.ledger.add_energy(absorbed, outgoing);
        self.ledger
            .add_clear(clear[0], clear[1], outgoing + clear[2]);
        let (state, moisture, air) = (&self.state, &self.moisture, &self.air);
        self.ledger.end_step(self.grid.areas(), || {
            state.is_healthy() && moisture.is_healthy() && air.is_healthy()
        });
    }

    /// Carries the heat of the columns with the rotational part of the wind
    /// of the lower layer. The air crosses the edges, and open water adds
    /// its heat capacity to that of its cell. The ground and the floes keep
    /// their temperatures.
    fn transport_heat(&mut self) {
        let s = &self.setup;
        let p = &s.params;
        for i in 0..self.grid.len() {
            self.capacity[i] = if s.land[i] || self.state.ice[i] > 0.0 {
                s.air_capacity
            } else {
                s.air_capacity + p.ocean_capacity
            };
        }
        let substeps = self.air.heat_substeps(s.dt);
        self.advection.prepare(&self.grid, self.air.psi(), substeps);
        self.advection.advect(
            &self.grid,
            s.radius_m,
            s.moving_capacity,
            &self.capacity,
            s.dt,
            &mut self.state.temperature,
        );
    }

    /// The transport of the heat of the columns.
    pub fn advection(&self) -> &Advection {
        &self.advection
    }

    /// Takes back the evaporation of the open sea above the equilibrium
    /// evaporation of the energy of its surface: the light that it absorbs
    /// and the heat that the currents brought to or took from the cell in the step, which
    /// `transport_ocean_heat` leaves in `h`.
    fn bound_sea_evaporation(&mut self) {
        let s = &self.setup;
        let p = &s.params;
        let st = &self.state;
        let mo = &mut self.moisture;
        // R3 loop switch: ISOTHERM_SEA_CAP=0 takes the bound away.
        let off = std::env::var("ISOTHERM_SEA_CAP").is_ok_and(|v| v == "0");
        for i in 0..self.grid.len() {
            self.capped[i] = 0.0;
            if off || s.land[i] || st.ice[i] > 0.0 {
                continue;
            }
            let dqs = saturation(st.temperature[i], s.atmosphere.surface_pressure_pa).1;
            let available = self.surface_light[i] + self.h[i];
            let most = water::equilibrium_evaporation(p, dqs, available);
            let excess = self.evap[i] - most;
            if excess > 0.0 {
                mo.humidity[i] = (mo.humidity[i] - s.dt * excess / s.column(i)).max(0.0);
                self.evap[i] = most;
                self.capped[i] = 1.0;
            }
        }
    }

    /// R13 loop: prints the zonal vapor-flux budget of the year by 10° band
    /// and by sector at 40-60N, and resets the sums.
    fn print_qflux(&mut self) {
        for j in 0..2 {
            for k in (2..crate::zonal::BANDS).step_by(3) {
                // Means over 2 bands of 2°, every 6°.
                let mut m = [0.0f64; 7];
                for kk in k - 1..=k {
                    for (x, y) in m.iter_mut().zip(self.dbgzz[j * crate::zonal::BANDS + kk]) {
                        *x += y;
                    }
                }
                if m[6] == 0.0 {
                    continue;
                }
                let lat = crate::zonal::Zonal::band_lat(k).to_degrees() - 1.0;
                eprintln!(
                    "dbgzz {} {lat:5.1}: u1 {:6.1} u2 {:5.1} v2 {:6.2} w* {:7.2} mm/s flux {:7.3} stress {:7.3} m2/s2",
                    ["DJF", "JJA"][j],
                    m[0] / m[6],
                    m[1] / m[6],
                    m[2] / m[6],
                    m[3] / m[6] * 1e3,
                    m[4] / m[6],
                    m[5] / m[6]
                );
            }
        }
        for d in &mut self.dbgzz {
            *d = [0.0; 7];
        }
        let r = self.setup.radius_m;
        let day = DAY_S;
        // Band sums: area, adv n, diff n, adv e, diff e, v, Qd, v Qd, col, P, E, u.
        let mut b = [[0.0f64; 14]; 18];
        // Sectors of 40-60N: area, adv e, diff e, adv n, diff n, col, P, E.
        let mut sec = [[0.0f64; 8]; 6];
        for (i, d) in self.dbgqf.iter().enumerate() {
            if d[7] == 0.0 {
                continue;
            }
            let n = d[7];
            let a = self.grid.area(i);
            let (lat, lon) = self.grid.lat_lon(i);
            let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
            let k = ((lat + 90.0) / 10.0).clamp(0.0, 17.0) as usize;
            let (v, qd) = (d[5] / n, d[6] / n);
            let x = [
                a,
                d[1] / n,
                d[3] / n,
                d[0] / n,
                d[2] / n,
                v,
                qd,
                v * qd,
                d[10] / n,
                d[8] / n * day,
                d[9] / n * day,
                d[4] / n,
                d[11] / n,
                d[12] / n,
            ];
            b[k][0] += a;
            for m in 1..14 {
                b[k][m] += a * x[m];
            }
            if (40.0..60.0).contains(&lat) {
                let lon = lon.rem_euclid(360.0);
                let j = match lon {
                    l if l >= 300.0 => 0,
                    l if l < 60.0 => 1,
                    l if l < 120.0 => 2,
                    l if l < 180.0 => 3,
                    l if l < 240.0 => 4,
                    _ => 5,
                };
                let y = [a, x[3], x[4], x[1], x[2], x[8], x[9], x[10]];
                sec[j][0] += a;
                for m in 1..8 {
                    sec[j][m] += a * y[m];
                }
            }
        }
        eprintln!(
            "dbgqf lat: north flux kg/m/s adv (mean/stat/time) diff, transport 1e8 kg/s adv diff, east flux adv diff, col kg/m2, P E mm/day, u v"
        );
        for (k, z) in b.iter().enumerate() {
            if z[0] == 0.0 {
                continue;
            }
            let m = |j: usize| z[j] / z[0];
            let lat = -85.0 + 10.0 * k as f64;
            let c = 2.0 * std::f64::consts::PI * r * lat.to_radians().cos() / 1e8;
            let mean = m(5) * m(6);
            let stat = m(7) - mean;
            let time = m(1) - m(7);
            eprintln!(
                "dbgqf {lat:4.0}: {:7.1} ({:6.1} {:6.1} {:6.1}) {:7.1} | {:6.2} {:6.2} | {:7.1} {:7.1} | {:5.1} | {:5.2} {:5.2} | {:5.2} {:5.2}",
                m(1),
                mean,
                stat,
                time,
                m(2),
                m(1) * c,
                m(2) * c,
                m(3),
                m(4),
                m(8),
                m(9),
                m(10),
                m(11),
                m(5)
            );
            eprintln!("dbgqu {lat:4.0}: u1 {:5.1} u2 {:5.1} m/s", m(12), m(13));
        }
        for (j, z) in sec.iter().enumerate() {
            let name = [
                "Atl300-0",
                "Eur0-60",
                "Asia60-120",
                "Asia120-180",
                "Pac180-240",
                "NAm240-300",
            ][j];
            let m = |k: usize| z[k] / z[0];
            eprintln!(
                "dbgqs {name}: east adv {:6.1} diff {:6.1} north adv {:6.1} diff {:6.1} col {:5.1} P {:5.2} E {:5.2}",
                m(1),
                m(2),
                m(3),
                m(4),
                m(5),
                m(6),
                m(7)
            );
        }
        let aq = |h: usize| {
            let root = self.eddy[h] / SYN_C5_M;
            SYN_C6_S * root * root
        };
        eprintln!(
            "dbgqk eddy N {:.3e} S {:.3e} m2/s, A_q at the peak N {:.3e} S {:.3e} m2/s",
            self.eddy[0],
            self.eddy[1],
            aq(0),
            aq(1)
        );
        if self.qd_shape_sum[37] > 0.0 {
            let mut line = String::from("dbgqd shape by 5 deg from 90S:");
            for k in 0..37 {
                line += &format!(" {:.2}", self.qd_shape_sum[k] / self.qd_shape_sum[37]);
            }
            eprintln!("{line}");
            self.qd_shape_sum = [0.0; 38];
        }
        self.dbgqf.iter_mut().for_each(|d| *d = [0.0; 13]);
    }

    /// Carries the humidity with the wind of the step, and diffuses it with
    /// the diffusivity of the eddies of each hemisphere, through the
    /// multigrid of the energy balance.
    fn transport_humidity(&mut self) {
        let s = &self.setup;
        self.supply.copy_from_slice(&self.moisture.humidity);
        {
            let season = match self.month() {
                11 | 0 | 1 => Some(0),
                5..=7 => Some(1),
                _ => None,
            };
            if let Some(j) = season {
                let z = self.air.zonal();
                for k in 0..crate::zonal::BANDS {
                    let d = &mut self.dbgzz[j * crate::zonal::BANDS + k];
                    d[0] += z.u1[k];
                    d[1] += z.u2[k];
                    d[2] += z.v2[k];
                    d[3] += z.wstar[k];
                    d[4] += z.eddy_flux[k];
                    d[5] += z.eddy_stress[k];
                    d[6] += 1.0;
                }
            }
        }
        {
            let qwind = std::env::var("ISOTHERM_QWIND").is_ok_and(|v| v != "0");
            let qtw = std::env::var("ISOTHERM_QTW").is_ok_and(|v| v != "0");
            let wind = if qtw {
                &self.qtw_wind
            } else if qwind {
                self.air.vapor_wind()
            } else {
                self.air.wind()
            };
            self.humidity.add_flux(
                &self.grid,
                s,
                wind,
                &self.moisture.humidity,
                &mut self.dbgqf,
            );
            let p = &s.params;
            let depth = p.transport_depth_m / p.humidity_depth_m;
            for (i, d) in self.dbgqf.iter_mut().enumerate() {
                let c = s.column(i) * self.moisture.humidity[i];
                d[6] += depth * c;
                d[7] += 1.0;
                d[8] += self.precip[i];
                d[9] += self.evap[i];
                d[10] += c;
                d[11] += self.air.layer_u()[i][0];
                d[12] += self.air.layer_u()[i][1];
            }
        }
        self.humidity
            .advect(&self.grid, &s.air_mass, s.dt, &mut self.moisture.humidity);
        let env = |k: &str, d: f64| -> f64 {
            std::env::var(k)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(d)
        };
        if env("ISOTHERM_Q_EDDY", 0.0) > 0.0 {
            // Explicit diffusion in flux form, with a diffusivity that peaks
            // in the storm tracks.
            let (peak, width, trop, factor) = (
                env("ISOTHERM_Q_PEAK", 45.0),
                env("ISOTHERM_Q_WIDTH", 15.0),
                env("ISOTHERM_Q_TROP", 0.1),
                env("ISOTHERM_Q_FACTOR", 1.0),
            );
            let n = self.grid.len();
            // R13 loop: ISOTHERM_QD_SHAPE=1 takes the shape of the vapor
            // diffusivity from the baroclinicity of the model: the gradient
            // of the zonal mean sea-level temperature by 5° band, over its
            // largest value in the hemisphere, to the power of the eddy
            // exponent (Lu et al. 2022), as the diffusivity of each hemisphere.
            // ISOTHERM_QD_SHAPE=2: the Eady growth rate of the zonal model,
            // f (u1 - u2) (Lindzen and Farrell 1980; Hoskins and Valdes 1990),
            // in place of the gradient.
            let shape_mode = env("ISOTHERM_QD_SHAPE", 0.0);
            let qd_shape = shape_mode > 0.0;
            if qd_shape {
                let mut zt = [[0.0f64; 2]; 36];
                for i in 0..n {
                    let lat = self.grid.lat_lon(i).0.to_degrees();
                    let k = ((lat + 90.0) / 5.0).clamp(0.0, 35.0) as usize;
                    let a = self.grid.area(i);
                    let x = if shape_mode >= 3.0 {
                        // R15 loop: ISOTHERM_QD_SHAPE=3 is the diffusivity of
                        // the mixing length, K = sigma L^2 (Green 1970; Stone
                        // 1972; Held and Larichev 1996), with the Eady growth
                        // rate sigma ~ f (u1 - u2) and L = min(L_R, 1.6 L_R45)
                        // ~ 1 / max(|f|, f45 / 1.6), as in the zonal model.
                        // Mode 4 takes it to the power of the eddy exponent.
                        let [u1, u2] = self.air.layer_u()[i];
                        let f = (2.0 * s.omega * lat.to_radians().sin()).abs();
                        let f_cap = std::f64::consts::SQRT_2 * s.omega.abs() / 1.6;
                        let shear = ((u1 - u2) * s.omega.signum()).max(0.0);
                        f * shear / f.max(f_cap).powi(2)
                    } else if shape_mode >= 2.0 {
                        let [u1, u2] = self.air.layer_u()[i];
                        let f = (2.0 * s.omega * lat.to_radians().sin()).abs();
                        (f * (u1 - u2)).max(0.0)
                    } else {
                        self.state.temperature[i]
                    };
                    zt[k][0] += a * x;
                    zt[k][1] += a;
                }
                let t: Vec<f64> = zt.iter().map(|z| z[0] / z[1]).collect();
                let mut g = [0.0f64; 37];
                for k in 1..36 {
                    g[k] = if shape_mode >= 2.0 {
                        0.5 * (t[k] + t[k - 1])
                    } else {
                        (t[k] - t[k - 1]).abs()
                    };
                }
                let mut sm = [0.0f64; 37];
                for k in 1..36 {
                    sm[k] = 0.25 * g[k - 1] + 0.5 * g[k] + 0.25 * g[k + 1];
                }
                let top = env("ISOTHERM_QD_POLE", 80.0);
                let mut most = [0.0f64; 2];
                for k in 1..36 {
                    let lat = -90.0 + 5.0 * k as f64;
                    if lat.abs() <= top {
                        let h = usize::from(lat < 0.0);
                        most[h] = most[h].max(sm[k]);
                    }
                }
                let ex = if shape_mode == 3.0 {
                    1.0
                } else {
                    s.params.eddy_exponent
                };
                for k in 0..37 {
                    let lat = -90.0 + 5.0 * k as f64;
                    let h = usize::from(lat < 0.0);
                    self.qd_shape[k] = if most[h] > 0.0 {
                        (sm[k] / most[h]).min(1.0).powf(ex)
                    } else {
                        0.0
                    };
                    self.qd_shape_sum[k] += self.qd_shape[k];
                }
                self.qd_shape_sum[37] += 1.0;
            }
            // R3 loop: the local factor of the storm tracks, the size of the
            // gradient of the sea-level temperature over its mean in the
            // latitude band, to the power ISOTHERM_Q_LOCAL.
            let power = env("ISOTHERM_Q_LOCAL", 0.0);
            let mut local = vec![1.0f64; n];
            if power > 0.0 {
                let t = &self.state.temperature;
                let width = (4.0 * std::f64::consts::PI / n as f64).sqrt();
                let band = |c: [f64; 3]| (c[2].clamp(-1.0, 1.0).asin() / width).floor() as i64;
                let mut sums = std::collections::HashMap::new();
                let mut size = vec![0.0f64; n];
                for i in 0..n {
                    let mut g2 = 0.0;
                    for e in self.grid.edges(i) {
                        let d = (t[e.neighbor as usize] - t[i]) / (e.distance * s.radius_m);
                        g2 += d * d;
                    }
                    size[i] = (g2 / 2.0).sqrt();
                    let a = self.grid.area(i);
                    let m = sums.entry(band(self.grid.center(i))).or_insert((0.0, 0.0));
                    m.0 += a * size[i];
                    m.1 += a;
                }
                for i in 0..n {
                    let (g, a) = sums[&band(self.grid.center(i))];
                    let mean: f64 = g / a;
                    if mean > 0.0 {
                        local[i] = (size[i] / mean).powf(power).clamp(0.25, 4.0);
                    }
                }
            }
            let mut rates = vec![[0.0f64; 4]; n];
            let mut worst: f64 = 0.0;
            for (i, rate) in rates.iter_mut().enumerate() {
                let mut sum = 0.0;
                for (k, e) in self.grid.edges(i).iter().enumerate() {
                    let j = e.neighbor as usize;
                    let mid = crate::grid::normalize(crate::grid::add(
                        self.grid.center(i),
                        self.grid.center(j),
                    ));
                    let lat = mid[2].clamp(-1.0, 1.0).asin().to_degrees();
                    let h = usize::from(lat < 0.0);
                    let shape = trop + (1.0 - trop) * (-((lat.abs() - peak) / width).powi(2)).exp();
                    let kq = if env("ISOTHERM_QD", 0.0) > 0.0 {
                        // R13 loop: the moist eddy diffusivity D_m of Armour
                        // et al. (2019, Sect. 2c) on the flux (p_s/g) D_m ∇q,
                        // in the form K_q ∇(m q) of the column m = ρ H_q,
                        // with the latitude shape of A_q = c6 K (shape²).
                        let dm = env("ISOTHERM_QD", 0.0);
                        let pg = s.atmosphere.surface_pressure_pa / s.gravity;
                        // ISOTHERM_QD_TROP: the floor of the shape (default 0).
                        let g = if qd_shape {
                            let x = ((lat + 90.0) / 5.0).clamp(0.0, 36.0);
                            let k = (x.floor() as usize).min(35);
                            let w = x - k as f64;
                            ((1.0 - w) * self.qd_shape[k] + w * self.qd_shape[k + 1]).sqrt()
                        } else {
                            env("ISOTHERM_QD_TROP", 0.0)
                                + (1.0 - env("ISOTHERM_QD_TROP", 0.0))
                                    * (-((lat.abs() - peak) / env("ISOTHERM_QD_WIDTH", width))
                                        .powi(2))
                                    .exp()
                        };
                        factor * dm * pg / s.column_kg * g * g
                    } else if env("ISOTHERM_Q_CX", 0.0) > 0.0 {
                        // A_q = c6 K, with √K = A_T / c5 (Willeit et al. 2022,
                        // Eqs. A50-A51, Table A4).
                        let root = self.eddy[h] * shape / SYN_C5_M;
                        factor * SYN_C6_S * root * root
                    } else {
                        factor * self.eddy[h] * shape
                    };
                    let kq = kq * 0.5 * (local[i] + local[j]);
                    let over = s.air_mass[i].min(s.air_mass[j]) / s.air_mass[i];
                    let r = kq / (s.radius_m * s.radius_m) * e.length
                        / (e.distance * self.grid.area(i))
                        * over;
                    rate[k] = r;
                    sum += r;
                }
                worst = worst.max(sum * s.dt);
            }
            {
                let q = &self.moisture.humidity;
                for i in 0..n {
                    let (east, north) = crate::circulation::east_north(self.grid.center(i));
                    let mut f = [0.0; 3];
                    let mut half = 0.0;
                    for (k, e) in self.grid.edges(i).iter().enumerate() {
                        let j = e.neighbor as usize;
                        let flux = rates[i][k]
                            * (q[i] - q[j])
                            * self.grid.area(i)
                            * s.radius_m
                            * s.column(i);
                        f = crate::grid::add(f, crate::grid::scale(e.normal, flux));
                        half += 0.5 * e.length;
                    }
                    self.dbgqf[i][2] += crate::grid::dot(f, east) / half;
                    self.dbgqf[i][3] += crate::grid::dot(f, north) / half;
                }
            }
            let sub = ((worst / 0.4).ceil() as usize).max(1);
            let h = s.dt / sub as f64;
            for _ in 0..sub {
                self.lap.copy_from_slice(&self.moisture.humidity);
                for i in 0..n {
                    let mut d = 0.0;
                    for (k, e) in self.grid.edges(i).iter().enumerate() {
                        d += rates[i][k] * (self.lap[e.neighbor as usize] - self.lap[i]);
                    }
                    self.moisture.humidity[i] = self.lap[i] + h * d;
                }
            }
            self.delta.fill(0.0);
        } else {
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
        }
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
        // The convergence of the transport and the evaporation.
        let factor = s.params.convergence_factor;
        for i in 0..self.grid.len() {
            let c = s.column(i) * (self.moisture.humidity[i] - self.supply[i]) / s.dt;
            self.conv[i] = factor * c;
            self.evap_prev[i] = self.evap[i];
            let (lat, lon) = self.grid.lat_lon(i);
            let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
            let ob = if (-3.0..3.0).contains(&lat) && (-150.0..-90.0).contains(&lon) {
                Some(0)
            } else if (-20.0..-5.0).contains(&lat) && (-85.0..-75.0).contains(&lon) {
                Some(1)
            } else if (20.0..35.0).contains(&lat) && (-170.0..-130.0).contains(&lon) {
                Some(2)
            } else if (-3.0..3.0).contains(&lat) && (130.0..170.0).contains(&lon) {
                Some(3)
            } else {
                None
            };
            let lon_e = lon.rem_euclid(360.0);
            if !s.land[i] && lat.abs() < 3.0 && (120.0..280.0).contains(&lon_e) {
                let c = self.grid.center(i);
                let (east, _) = crate::circulation::east_north(c);
                let p = &mut self.dbgp[((lon_e - 120.0) / 20.0) as usize];
                p[0] += 1.0;
                p[1] += crate::grid::dot(self.circulation.stress()[i], east);
                p[2] += self.circulation.upwelling()[i] * 50.0 * DAY_S;
                p[3] += self.state.deep[i] - 273.15;
                p[4] += self.circulation.thermo_h()[i];
                p[5] += self.state.temperature[i] - 273.15;
            }
            if let (Some(k), false) = (ob, s.land[i]) {
                let up = self.circulation.upwelling()[i];
                let o = &mut self.dbgo[k];
                o[0] += 1.0;
                o[1] += self.state.temperature[i] - 273.15;
                o[2] += self.state.deep[i] - 273.15;
                o[3] += up * 50.0 * DAY_S;
            }
            if s.land[i] && (10.0..70.0).contains(&lat) {
                let m = self.ledger.month();
                let band = ((lat - 10.0) / 20.0) as usize;
                let season = [
                    Some(0),
                    if (5..8).contains(&m) { Some(1) } else { None },
                    if m == 11 || m < 2 { Some(2) } else { None },
                ];
                let ta = self.state.temperature[i] - s.lapse * s.height_m[i];
                let tscreen = s.surface_air_k(&self.state, i);
                let qh = water::humidity_at_height(
                    self.moisture.humidity[i],
                    s.height_m[i],
                    s.humidity_scale_m,
                );
                let rh_screen = qh / saturation(tscreen, s.atmosphere.surface_pressure_pa).0;
                let w = self.dbgw[i];
                for q in season.into_iter().flatten() {
                    let d = &mut self.dbgw_acc[band][q];
                    for (x, v) in d.iter_mut().zip([
                        1.0,
                        self.evap[i] * DAY_S,
                        self.conv_avg[i] * DAY_S,
                        w[0] * DAY_S,
                        w[1] * DAY_S,
                        w[2] * DAY_S,
                        w[3],
                        w[4],
                        rh_screen,
                        ta - tscreen,
                    ]) {
                        *x += v;
                    }
                }
            }
            for (k, b) in cboxes().iter().enumerate() {
                let lon_in2 = if b.3 <= b.4 {
                    (b.3..=b.4).contains(&lon)
                } else {
                    lon >= b.3 || lon <= b.4
                };
                let m = self.ledger.month();
                let q = if (5..8).contains(&m) {
                    Some(0)
                } else if m == 11 || m < 2 {
                    Some(1)
                } else {
                    None
                };
                let which = if !lon_in2 {
                    None
                } else if s.land[i] {
                    Some(0)
                } else {
                    Some(1)
                };
                for q in [q, Some(2 + m)] {
                    if let (Some(q), Some(wh), true) = (q, which, (b.1..=b.2).contains(&lat)) {
                        // Column storage of the air (and of the open water for the sea).
                        let cap = if s.land[i] || self.state.ice[i] > 0.0 {
                            s.air_capacity
                        } else {
                            s.air_capacity + s.params.ocean_capacity
                        };
                        let store = cap * (self.state.temperature[i] - self.e_t0[i]) / s.dt;
                        let d = &mut self.dbge[k][wh][q];
                        d[0] += 1.0;
                        d[1] += self.sun[i];
                        d[2] += self.e_asr[i];
                        d[3] += self.e_olr[i];
                        d[4] += self.e_adv[i];
                        d[5] += store;
                        d[6] += self.evap[i] * s.params.lv;
                        d[7] += self.cloud[i];
                        d[8] += self.e_ground[i];
                        d[9] += if s.land[i] { 0.0 } else { self.h[i] };
                        d[10] += self.e_gms[i];
                        if wh == 1 && q < 2 {
                            let kind = usize::from(self.cloud_kind[i]).min(2);
                            let g = &mut self.dbgk[k];
                            g[0] += 1.0;
                            g[1 + kind] += 1.0;
                            g[4 + kind] += self.cloud[i];
                        }
                    }
                }
                let lon_in = if b.3 <= b.4 {
                    (b.3..=b.4).contains(&lon)
                } else {
                    lon >= b.3 || lon <= b.4
                };
                let sea_box = b.0.ends_with('S');
                if s.land[i] != sea_box && (b.1..=b.2).contains(&lat) && lon_in {
                    let m = self.ledger.month();
                    let season = [
                        Some(0),
                        if (5..8).contains(&m) { Some(1) } else { None },
                        if m == 11 || m < 2 { Some(2) } else { None },
                        Some(3 + m),
                    ];
                    for q in season.into_iter().flatten() {
                        let d = &mut self.dbgc[k][q];
                        d[0] += 1.0;
                        d[1] += self.conv_avg[i] * DAY_S;
                        d[2] += self.evap[i] * DAY_S;
                        d[3] += self.precip[i] * DAY_S;
                        let w = self.dbgw[i];
                        for j in 0..5 {
                            d[4 + j] += if j < 3 { w[j] * DAY_S } else { w[j] };
                        }
                        d[9] += self.state.temperature[i] - 273.15;
                        // R15 loop: the surface wind speed in a sea box.
                        d[10] += if s.land[i] {
                            water::wetness(&s.params, self.moisture.soil[i])
                        } else if aml_on() && !self.aml_t.is_empty() {
                            self.aml_t[i] - self.state.temperature[i]
                        } else if std::env::var("ISOTHERM_SEA_DT").is_ok() {
                            self.sea_dt.get(i).copied().unwrap_or(0.0)
                        } else {
                            self.dbg_speed.get(i).copied().unwrap_or(0.0)
                        };
                    }
                }
            }
            if lat.abs() < 20.0 {
                let a = self.grid.area(i);
                let z = &mut self.dbgz[((lat + 20.0) / 2.5) as usize];
                z[0] += a;
                z[1] += a * c * DAY_S;
                z[2] += a * self.conv_avg[i] * DAY_S;
                z[3] += a * self.evap[i] * DAY_S;
                z[4] += a * self.precip[i] * DAY_S;
            }
            let b = if (-10.0..0.0).contains(&lat) && (-70.0..-50.0).contains(&lon) {
                0
            } else if (15.0..30.0).contains(&lat) && (0.0..30.0).contains(&lon) {
                1
            } else if (40.0..55.0).contains(&lat) && (-50.0..-20.0).contains(&lon) {
                2
            } else if (15.0..30.0).contains(&lat) && (-140.0..-120.0).contains(&lon) {
                3
            } else if (45.0..55.0).contains(&lat) && (0.0..25.0).contains(&lon) {
                4
            } else if (33.0..43.0).contains(&lat) && (-90.0..-75.0).contains(&lon) {
                5
            } else if (-55.0..-40.0).contains(&lat) {
                6
            } else {
                continue;
            };
            let d = &mut self.dbg[b];
            d[0] += 1.0;
            d[1] += c * DAY_S;
            d[2] += self.evap[i] * DAY_S;
            d[3] += self.dbg_r[i];
            d[4] += self.precip[i] * DAY_S;
            d[5] += self.conv_avg[i] * DAY_S;
            d[6] += self.capped[i];
        }
        // Smooth the convergence: conservative passes between neighbors,
        // then a relaxation in time.
        let passes: usize = std::env::var("ISOTHERM_C_SMOOTH")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let tau_days: f64 = std::env::var("ISOTHERM_C_TAU")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        for _ in 0..passes {
            self.conv_tmp.copy_from_slice(&self.conv);
            for i in 0..self.grid.len() {
                let ai = self.grid.area(i);
                let mut d = 0.0;
                for e in self.grid.edges(i) {
                    let j = e.neighbor as usize;
                    let w = ai.min(self.grid.area(j)) / ai;
                    d += 0.2 * w * (self.conv_tmp[j] - self.conv_tmp[i]);
                }
                self.conv[i] = self.conv_tmp[i] + d;
            }
        }
        let relax = if tau_days > 0.0 {
            1.0 - (-s.dt / (tau_days * DAY_S)).exp()
        } else {
            1.0
        };
        // R14 loop: ISOTHERM_QREC=1 (land) or 2 (all cells) counts only the
        // share of the evaporation that falls in the cell where it
        // evaporates, the recycling ratio E L / (E L + 2 F) of Trenberth
        // (1999, Eq. 6), with the length L of the cell and the vapor flux
        // F = W |u| through it. The rest of the evaporation is carried
        // away with the humidity.
        static QREC: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
        let qrec = *QREC.get_or_init(|| {
            std::env::var("ISOTHERM_QREC")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0)
        });
        let wind = self.air.wind();
        for i in 0..self.grid.len() {
            self.conv_avg[i] += relax * (self.conv[i] - self.conv_avg[i]);
            let e = self.evap[i];
            // 3: land, only where the convergence is not positive: deep
            // convection needs the convergence of the large-scale flow (Kuo
            // 1965), so in a diverging column the evaporation leaves with
            // the air.
            let cut = match qrec {
                1 => s.land[i],
                2 => true,
                3 | 4 => s.land[i] && self.conv_avg[i] <= 0.0,
                _ => false,
            };
            let share = if cut {
                let l = self.grid.area(i).sqrt() * s.radius_m;
                let u = wind[i];
                let speed = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
                let flux = self.moisture.humidity[i].max(0.0) * s.column(i) * speed;
                let el = e.max(0.0) * l;
                if el > 0.0 {
                    el / (el + 2.0 * flux)
                } else {
                    1.0
                }
            } else {
                1.0
            };
            // 4: as 3, by the share of the weak temperature gradient, the
            // regime of deep convection.
            let share = if qrec == 4 {
                let w = self.rain_share[i];
                w * share + (1.0 - w)
            } else {
                share
            };
            self.supply[i] = self.conv_avg[i] + share * e;
        }
        if (self.ledger.step + 1).is_multiple_of(u64::from(STEPS_PER_YEAR)) {
            for (k, d) in self.dbg.iter().enumerate() {
                let n = d[0];
                eprintln!(
                    "dbg box {k}: C {:.2} Cs {:.2} E {:.2} r {:.2} P {:.2} mm/day capped {:.2}",
                    d[1] / n,
                    d[5] / n,
                    d[2] / n,
                    d[3] / n,
                    d[4] / n,
                    d[6] / n
                );
            }
            self.dbg = [[0.0; 7]; 7];
            for (k, z) in self.dbgz.iter().enumerate() {
                eprintln!(
                    "dbgz {:5.1}: C {:.2} Cs {:.2} E {:.2} P {:.2}",
                    -18.75 + 2.5 * k as f64,
                    z[1] / z[0],
                    z[2] / z[0],
                    z[3] / z[0],
                    z[4] / z[0]
                );
            }
            self.dbgz = [[0.0; 5]; 16];
            for (k, d) in self.dbgeis.iter().enumerate() {
                if d[0] > 0.0 {
                    eprintln!(
                        "dbgeis {:4.0}: EIS {:.1} low {:.2} cloud {:.2}",
                        -85.0 + 10.0 * k as f64,
                        d[1] / d[0],
                        d[2] / d[0],
                        d[3] / d[0]
                    );
                }
            }
            self.dbgeis = [[0.0; 4]; 18];
            self.print_qflux();
            for (k, o) in self.dbgo.iter().enumerate() {
                let name = ["cold tongue", "Peru coast", "N Pacific gyre", "W Pacific"][k];
                eprintln!(
                    "dbgo {name}: SST {:.1} deep {:.1} upwelling {:.2} m/day",
                    o[1] / o[0],
                    o[2] / o[0],
                    o[3] / o[0]
                );
            }
            self.dbgo = [[0.0; 4]; 4];
            let mut line = String::from("dbgp lonE: taux mN/m2 / up m/day / deep / h m / SST:");
            for (k, p) in self.dbgp.iter().enumerate() {
                let c = p[0].max(1.0);
                line += &format!(
                    " {}:{:.0}/{:.2}/{:.1}/{:.0}/{:.1}",
                    120 + 20 * k,
                    1e3 * p[1] / c,
                    p[2] / c,
                    p[3] / c,
                    p[4] / c,
                    p[5] / c
                );
            }
            eprintln!("{line}");
            self.dbgp = [[0.0; 6]; 8];
            for (b, g) in cboxes().iter().zip(&mut self.dbgk) {
                let c = g[0].max(1.0);
                eprintln!(
                    "dbgk {} sea JJA+DJF: share humid {:.2} conv {:.2} stable {:.2}; cloud from humid {:.2} conv {:.2} stable {:.2}",
                    b.0,
                    g[1] / c,
                    g[2] / c,
                    g[3] / c,
                    g[4] / c,
                    g[5] / c,
                    g[6] / c
                );
                *g = [0.0; 7];
            }
            for (b, e) in cboxes().iter().zip(&mut self.dbge) {
                for (wh, name) in [(0, "land"), (1, "sea")] {
                    for (q, season) in [(0, "JJA"), (1, "DJF")] {
                        let d = e[wh][q];
                        let c = d[0].max(1.0);
                        let (sun, asr, olr, adv, store) =
                            (d[1] / c, d[2] / c, d[3] / c, d[4] / c, d[5] / c);
                        eprintln!(
                            "dbge {} {name} {season}: sun {sun:.0} ASR {asr:.0} alb {:.2} OLR {olr:.0} TOA {:.0} adv {adv:.0} diff+rest {:.0} gms {:.0} store {store:.0} LE {:.0} cloud {:.2} ground light {:.0} ocean conv {:.0} W/m2",
                            b.0,
                            1.0 - asr / sun.max(1e-9),
                            asr - olr,
                            store - (asr - olr) - adv - d[10] / c,
                            d[10] / c,
                            d[6] / c,
                            d[7] / c,
                            d[8] / c,
                            d[9] / c
                        );
                    }
                }
                let mut line = String::new();
                for d in &e[0][2..] {
                    let c = d[0].max(1.0);
                    line += &format!(
                        " | ASR {:.0} OLR {:.0} adv {:.0} gms {:.0} st {:.0} LE {:.0} cl {:.2} gr {:.0}",
                        d[2] / c,
                        d[3] / c,
                        d[4] / c,
                        d[10] / c,
                        d[5] / c,
                        d[6] / c,
                        d[7] / c,
                        d[8] / c
                    );
                }
                eprintln!("dbgn {}:{}", b.0, line);
                *e = [[[0.0; 11]; 14]; 2];
            }
            for (k, band) in self.dbgw_acc.iter_mut().enumerate() {
                for (q, d) in band.iter_mut().enumerate() {
                    let c = d[0].max(1.0);
                    eprintln!(
                        "dbgw land {}N {}: E {:.2} C {:.2} Pconv {:.2} Pdriz {:.2} Psat {:.2} RHrain {:.2} RHair {:.2} RHscreen {:.2} Tair-Tscreen {:.1}",
                        ["10-30", "30-50", "50-70"][k],
                        ["year", "JJA", "DJF"][q],
                        d[1] / c,
                        d[2] / c,
                        d[3] / c,
                        d[4] / c,
                        d[5] / c,
                        d[6] / c,
                        d[7] / c,
                        d[8] / c,
                        d[9] / c
                    );
                    *d = [0.0; 11];
                }
            }
            for (b, d) in cboxes().iter().zip(&mut self.dbgc) {
                let f = |x: &[f64; 11]| {
                    let n = x[0].max(1.0);
                    format!(
                        "C {:.2} E {:.2} P {:.2} (conv {:.2} driz {:.2} sat {:.2} r {:.2} rc {:.2})",
                        x[1] / n,
                        x[2] / n,
                        x[3] / n,
                        x[4] / n,
                        x[5] / n,
                        x[6] / n,
                        x[7] / n,
                        x[8] / n
                    )
                };
                eprintln!(
                    "dbgc {}: year {} | JJA {} | DJF {}",
                    b.0,
                    f(&d[0]),
                    f(&d[1]),
                    f(&d[2])
                );
                let mut line = String::new();
                for x in &d[3..] {
                    let n = x[0].max(1.0);
                    line += &format!(
                        " | P {:.1} C {:.1} E {:.1} cv {:.1} dz {:.1} st {:.1} r {:.2} T {:.1} b {:.2}",
                        x[3] / n,
                        x[1] / n,
                        x[2] / n,
                        x[4] / n,
                        x[5] / n,
                        x[6] / n,
                        x[7] / n,
                        x[9] / n,
                        x[10] / n
                    );
                }
                eprintln!("dbgm {}:{}", b.0, line);
                *d = [[0.0; 11]; 15];
            }
            // The northward heat transport of the ocean at each 10° from
            // the convergence of the bands, in PW.
            let steps = self.oht[36].max(1.0);
            let mut cum = 0.0;
            let mut line = String::from("dbg OHT PW:");
            for k in 0..36 {
                cum -= self.oht[k] / steps;
                if k % 2 == 1 && k < 35 {
                    line += &format!(" {}:{:.2}", -90 + 5 * (k as i32 + 1), cum / 1e15);
                }
            }
            line += &format!(" residual {:.2}", cum / 1e15);
            eprintln!("{line}");
            let mut cum = 0.0;
            let mut line = String::from("dbg AHT PW:");
            for k in 0..36 {
                cum -= self.aht[k] / steps;
                if k % 2 == 1 && k < 35 {
                    line += &format!(" {}:{:.2}", -90 + 5 * (k as i32 + 1), cum / 1e15);
                }
            }
            line += &format!(
                " residual {:.3} (diffusion {:.3} advection {:.3})",
                cum / 1e15,
                -self.aht_parts[0] / steps / 1e15,
                -self.aht_parts[1] / steps / 1e15
            );
            self.aht_parts = [0.0; 2];
            line += &format!(
                " gms fixer {:.3} gross {:.1} cut fixer {:.3} W/m2",
                self.gms_fix[0] / steps,
                self.gms_fix[1] / steps,
                self.gms_fix[2] / steps
            );
            self.gms_fix = [0.0; 3];
            eprintln!("{line}");
            for (k, z) in self.zrad.iter().enumerate() {
                let a = z[0].max(1e-300);
                eprintln!(
                    "dbgr {:+03}..{:+03}: sun {:.0} ASR {:.1} clearASR {:.1} OLR {:.1} clearOLR {:.1} cloud {:.2} ice {:.2} land {:.2} window {:.1} share {:.4}",
                    -90 + 10 * k as i32,
                    -80 + 10 * k as i32,
                    z[1] / a,
                    z[2] / a,
                    z[3] / a,
                    z[4] / a,
                    z[5] / a,
                    z[6] / a,
                    z[7] / a,
                    z[8] / a,
                    z[9] / a,
                    z[0] / self.zrad.iter().map(|z| z[0]).sum::<f64>()
                );
            }
            self.zrad = [[0.0; 10]; 18];
            eprintln!(
                "dbg ocean heat made PW: diffusion {:.3} advection {:.3}",
                self.oht_parts[0] / steps / 1e15,
                self.oht_parts[1] / steps / 1e15
            );
            self.oht_parts = [0.0; 2];
            self.aht = [0.0; 36];
            self.oht = [0.0; 37];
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
        let mut air = self.air.state();
        air.push(PREVIEW_TAG);
        RunState::from_parts(
            self.grid.n(),
            &self.state,
            &self.ledger,
            self.circulation.streamfunction(),
            &air,
        )
        .with_water(self.moisture.clone())
    }

    /// A run that continues a saved state on `world`.
    pub fn restore(world: &World, state: RunState) -> Result<PreviewModel, String> {
        PreviewModel::restore_with_params(world, state, Params::earth())
    }

    /// A run that continues a saved state on `world` with the constants
    /// `params`.
    pub fn restore_with_params(
        world: &World,
        state: RunState,
        params: Params,
    ) -> Result<PreviewModel, String> {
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
        let setup = Setup::new(world, &grid, loop_params(params));
        let moisture = if water.humidity.is_empty() {
            setup.initial_water(&state)
        } else if water.fits(grid.len()) {
            let mut water = water;
            water.rain.resize(grid.len(), 0.0);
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
        let parts = PreviewParts {
            state,
            moisture,
            ledger,
            circulation,
            humidity,
            air,
            spin_up_air,
        };
        Ok(PreviewModel::build(grid, setup, parts))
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
            &self.evap,
            &self.surface_light,
            &self.ground_most,
            &self.capped,
            &self.snowfall,
            &self.runoff,
            &self.cloud,
            &self.rain_share,
            &self.rain_kernel,
            &self.rain_t,
            &self.capacity,
        ]
        .iter()
        .map(|v| v.capacity())
        .chain(self.out_circulation.iter().map(Vec::capacity))
        .sum::<usize>();
        let own = f64s * 8
            + self.water.capacity() * size_of::<Water>()
            + self.frozen.capacity()
            + self.rain_band.capacity();
        own as u64
            + self.setup.heap_bytes()
            + self.state.heap_bytes()
            + self.ledger.heap_bytes()
            + self.grid.heap_bytes()
            + self.solver.heap_bytes()
            + self.ocean.heap_bytes()
            + self.drift.heap_bytes()
            + self.circulation.heap_bytes()
            + self.air.heap_bytes()
            + self.humidity.heap_bytes()
            + self.advection.heap_bytes()
            + self.moisture.heap_bytes()
    }
}

#[cfg(test)]
mod tests {
    use isotherm_world::{Planet, World};

    use super::*;

    fn ocean() -> PreviewModel {
        let mut world = World::flat("Ocean", Planet::earth(), 16);
        world.terrain.sea_level_m = 100.0;
        PreviewModel::new(&world, 16)
    }

    #[test]
    fn the_band_mean_of_the_rain_fades_with_the_equatorial_deformation_radius() {
        let (c, omega, a): (f64, f64, f64) = (78.0, 7.292e-5, 6.371e6);
        let l = (c * a / (2.0 * omega)).sqrt();
        assert_eq!(rain_share(0.0, c, omega, a), 1.0);
        let at_l = rain_share(l / a, c, omega, a);
        assert!((at_l - (-0.5f64).exp()).abs() < 1e-12, "{at_l}");
        assert!(rain_share(-l / a, c, omega, a) == at_l);
        assert!(rain_share(60f64.to_radians(), c, omega, a) < 0.01);
        // With no rotation, the whole planet has the band mean.
        assert_eq!(rain_share(1.0, c, 0.0, a), 1.0);
    }

    #[test]
    fn the_rain_follows_the_band_with_a_share_of_1_and_the_cell_with_0() {
        // Two sea cells at the same latitude on two faces of the equator,
        // with the same area.
        let probe = ocean();
        let n = probe.grid.n();
        let (i, j) = (n * n / 2 + n / 3, n * n + n * n / 2 + n / 3);
        assert_eq!(probe.rain_band[i], probe.rain_band[j]);
        assert!((probe.grid.area(i) - probe.grid.area(j)).abs() < 1e-12 * probe.grid.area(i));
        assert!(!probe.setup.land[i] && !probe.setup.land[j]);
        // The rain of cell `i` with the share `w`, after the change `dt_i`
        // of its own temperature and `dt_j` of that of cell `j`.
        let rain = |w: f64, dt_i: f64, dt_j: f64| {
            let mut m = ocean();
            m.rain_share.fill(w);
            let qs = saturation(
                m.state.temperature[i],
                m.setup.atmosphere.surface_pressure_pa,
            )
            .0;
            m.moisture.humidity[i] = 0.9 * qs;
            m.state.temperature[i] += dt_i;
            m.state.temperature[j] += dt_j;
            m.start_water();
            m.precip[i]
        };
        let base = rain(1.0, 0.0, 0.0);
        assert!(base > 0.0);
        // With the band mean, a swap of heat in the band leaves the rain.
        assert!((rain(1.0, 5.0, -5.0) - base).abs() <= 1e-9 * base);
        // With the temperature of the cell, the rain of `i` follows `i`
        // alone.
        let own = rain(0.0, 0.0, 0.0);
        assert!(rain(0.0, 5.0, -5.0) < 0.5 * own);
        assert!((rain(0.0, 0.0, -5.0) - own).abs() <= 1e-9 * own);
    }

    #[test]
    fn the_rain_kernel_spans_the_deformation_radius() {
        let (c, omega, a): (f64, f64, f64) = (78.0, 7.292e-5, 6.371e6);
        let k = rain_kernel(c, omega, a);
        assert_eq!(k.len(), RAIN_BANDS * RAIN_BANDS);
        let at = |i: usize, j: usize| k[i * RAIN_BANDS + j];
        assert_eq!(at(45, 45), 1.0);
        assert_eq!(at(45, 50), at(50, 45));
        assert!(at(45, 46) > at(45, 50) && at(45, 50) > at(45, 60));
        assert!(at(45, 75) < 0.01);
        // With no rotation, each band takes the whole planet.
        assert!(rain_kernel(c, 0.0, a).iter().all(|&f| f == 1.0));
    }

    #[test]
    fn the_temperature_of_the_rain_comes_from_the_cells_that_rained() {
        let mut m = ocean();
        let n = m.grid.n();
        let j = n * n / 2 + n / 3;
        let k = usize::from(m.rain_band[j]);
        m.state.temperature[j] += 10.0;
        m.start_water();
        let area_mean = m.rain_t[k];
        assert!(area_mean < m.state.temperature[j] - 5.0);
        // The rain of the step before falls in cell `j` alone.
        m.moisture.rain.fill(0.0);
        m.moisture.rain[j] = 1.0;
        m.start_water();
        assert!((m.rain_t[k] - m.state.temperature[j]).abs() < 1e-9);
    }
}
