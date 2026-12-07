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
use crate::grid::{Grid, dot};
use crate::humidity::Humidity;
use crate::ice_drift::{self, Drift, DriftParams, Heat};
use crate::ledger::Ledger;
use crate::model::{Params, RunState, SNOW_BANDS};
use crate::ocean::{Ocean, Water};
use crate::progress::{RunEnd, YearSummary};
use crate::setup::{Setup, State};
use crate::solver::Solver;
use crate::sun::insolation;
use crate::timing::{EACH_MONTH, EACH_STEP, Lap, Timing};
use crate::water::{self, DAY_S, WaterState};
use crate::{STEPS_PER_MONTH, STEPS_PER_YEAR};

/// The mean share `ln(1 + x) / x` of the flux of the new ice of the leads,
/// over thicknesses spread evenly from 0 to h0, with `x = c h0 / k_i`.
pub fn lead_share(x: f64) -> f64 {
    if x > 1e-9 { x.ln_1p() / x } else { 1.0 }
}

/// The least and the largest weight of a warm anomaly of a land cell in the
/// forcing of the damped mode. Tuned.
pub const LAND_WEIGHT_MIN: f64 = 1.0;
pub const LAND_WEIGHT_MAX: f64 = 3.5;
/// The height of the lifting condensation level at which a warm anomaly of
/// land has the weight 1, in m. Tuned.
pub const LCL_REFERENCE_M: f64 = 500.0;
/// The memory of the rain that heats the damped mode, in days. Tuned.
pub const RAIN_HEAT_MEMORY_DAYS: f64 = 5.0;
/// The temperature of the top of the anvils of the convective cloud, in K
/// (Hartmann and Larson 2002). Tuned.
pub const ANVIL_TOP_K: f64 = 220.0;
/// The height of the top of the low cloud of the stability, in m: the
/// `cloud_top_m` of the other clouds. Tuned.
pub const LOW_CLOUD_TOP_M: f64 = 4077.0;
/// The largest low cloud of the inversion strength. The fit of Wood and
/// Bretherton (2006) reaches it at an EIS of 11 K. Tuned.
pub const EIS_LOW_MAX: f64 = 0.8;
/// The relative humidity of the air whose moist adiabat sets the free air
/// at 700 hPa (Emanuel, Neelin and Bretherton 1994). Tuned.
pub const EIS_HUMIDITY: f64 = 0.8;
/// The mixing length of the moist static energy of the warm sector, in km
/// (after Frierson, Held and Zurita-Gotor 2006). Tuned.
pub const WARM_SECTOR_MIXING_KM: f64 = 2500.0;
/// The moist eddy diffusivity `D_m` of the vapor, in m²/s (Armour et al.
/// 2019, Sect. 2c). Tuned.
pub const VAPOR_DIFFUSIVITY: f64 = 0.96e6;
/// The poleward edge of the latitudes, in degrees, whose largest
/// baroclinicity scales the shape of the vapor diffusivity. Tuned.
pub const VAPOR_SHAPE_POLE_DEG: f64 = 80.0;
/// The passes of the smoothing of the convergence of the vapor. Tuned.
pub const CONVERGENCE_SMOOTH_PASSES: usize = 2;
/// The weight of each neighbor in a pass of the smoothing of the
/// convergence of the vapor. With four neighbors, the cell keeps 0.2 of its
/// own value. Tuned.
pub const CONVERGENCE_SMOOTH_WEIGHT: f64 = 0.2;
/// The rise of the lifting condensation level for each kelvin of dew point
/// depression, in m/K (Lawrence 2005).
pub const LCL_PER_K_M: f64 = 125.0;

/// The shape of the vapor diffusivity at each 5° of latitude from the
/// south pole, from the area sum `zt[k][0]` of the diffusivity of the mixing
/// length and the area `zt[k][1]` of each band of 5°: the mean of the
/// bands at each node, smoothed 1-2-1, over its largest value in the
/// hemisphere up to [`VAPOR_SHAPE_POLE_DEG`], to the power `exponent`. A
/// band with no cell, as at a small grid, takes the mean of the nearest
/// bands with cells on each side.
pub fn vapor_shape(zt: &[[f64; 2]; 36], exponent: f64) -> [f64; 37] {
    let own: Vec<Option<f64>> = zt
        .iter()
        .map(|z| (z[1] > 0.0).then(|| z[0] / z[1]))
        .collect();
    let t: Vec<f64> = (0..36)
        .map(|k| {
            own[k].unwrap_or_else(|| {
                let below = own[..k].iter().rev().find_map(|&x| x);
                let above = own[k + 1..].iter().find_map(|&x| x);
                match (below, above) {
                    (Some(a), Some(b)) => 0.5 * (a + b),
                    (Some(a), None) | (None, Some(a)) => a,
                    (None, None) => 0.0,
                }
            })
        })
        .collect();
    let mut g = [0.0f64; 37];
    for k in 1..36 {
        g[k] = 0.5 * (t[k] + t[k - 1]);
    }
    let mut sm = [0.0f64; 37];
    for k in 1..36 {
        sm[k] = 0.25 * g[k - 1] + 0.5 * g[k] + 0.25 * g[k + 1];
    }
    let mut most = [0.0f64; 2];
    for (k, &x) in sm.iter().enumerate().take(36).skip(1) {
        let lat = -90.0 + 5.0 * k as f64;
        if lat.abs() <= VAPOR_SHAPE_POLE_DEG {
            let h = usize::from(lat < 0.0);
            most[h] = most[h].max(x);
        }
    }
    std::array::from_fn(|k| {
        let lat = -90.0 + 5.0 * k as f64;
        let h = usize::from(lat < 0.0);
        if most[h] > 0.0 {
            (sm[k] / most[h]).min(1.0).powf(exponent)
        } else {
            0.0
        }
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

/// The potential temperature at 700 hPa of the free air, in K,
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
    /// The saved state of the rain and the anvils that the step carries
    /// to the next step, or empty.
    carry: Vec<f64>,
}

/// A run of the model on one world, on the CPU.
pub struct PreviewModel {
    /// The times of the parts of the steps, and the clock of the step.
    timing: Timing,
    clock: Lap,
    setup: Setup,
    state: State,
    ledger: Ledger,
    /// The reason of the failed check of a month.
    unhealthy: Option<&'static str>,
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
    /// The water of each cell.
    moisture: WaterState,
    /// The precipitation, the snowfall, and the runoff of each cell, in
    /// kg/(m² s) in a step and in mm/day after it, and its cloud cover.
    precip: Vec<f64>,
    /// The running mean of the rain that heats the damped mode, in
    /// kg/(m² s).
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
    t_prev: Vec<f64>,
    t_air: Vec<f64>,
    adv_c: Vec<f64>,
    spd: Vec<f64>,
    /// The water that the transport and the evaporation of the step
    /// before brought to each column, `C + E`, in kg/(m² s).
    supply: Vec<f64>,
    /// The convergence of the vapor of each column in the step, `C`, and a
    /// scratch copy, in kg/(m² s).
    conv: Vec<f64>,
    conv_tmp: Vec<f64>,
    snowfall: Vec<f64>,
    runoff: Vec<f64>,
    /// The sums of the loop print of the overturning over a year.
    moc_log: [f64; 13],
    cloud: Vec<f64>,
    /// The rain band of each cell, the share of the band mean in the
    /// temperature of the rain of each cell, the area of each band, and the
    /// mean sea-level temperature of each band in the step, in K.
    rain_band: Vec<u8>,
    rain_share: Vec<f64>,
    rain_kernel: Vec<f64>,
    rain_t: Vec<f64>,
    /// The kind of the cloud of each cell: 0 humidity, 1 convection, 2
    /// stability.
    cloud_kind: Vec<u8>,
    /// The infrared that the anvils of each band of the step before give
    /// to the air of the bands within the equatorial deformation radius,
    /// in W/m², and the sums of the step, in W/m² times the area.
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

/// The number of values of the carried state after the air in a saved run
/// of face size `n`: the running mean of the rain and the supply of each
/// cell, the sums of the anvils of each band, and the streamfunction of the
/// damped mode, which is the first guess of its next solve.
pub fn carry_len(n: usize) -> usize {
    2 * 6 * n * n + RAIN_BANDS + Air::psi_len(n)
}

/// The number of values of the state of the overturning of the sea after
/// the carried state in a saved run of face size `n`, as
/// [`crate::overturning::Overturning::carry`] gives it.
pub fn salt_len(n: usize) -> usize {
    5 * 6 * n * n + 1
}

/// Takes the tag and the carried state off a saved air of the SD model at
/// face size `n`, and returns the carried state. An air with the tag and no
/// carried state gives an empty carry. An air of another length keeps its
/// last value, so it does not fit the air of the model, and the run starts
/// its air cold.
pub fn untag_air(air: &mut Vec<f64>, n: usize) -> Vec<f64> {
    if air.last() != Some(&PREVIEW_TAG) {
        return Vec::new();
    }
    let len = Air::state_len(n);
    if air.len() == len + 1 {
        air.pop();
        Vec::new()
    } else if air.len() == len + carry_len(n) + 1
        || air.len() == len + carry_len(n) + salt_len(n) + 1
    {
        air.pop();
        air.split_off(len)
    } else {
        Vec::new()
    }
}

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
            carry: Vec::new(),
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
            carry,
        } = parts;
        let n = grid.len();
        let zeros = || vec![0.0; n];
        let rain_band: Vec<u8> = (0..n).map(|i| rain_band(grid.lat_lon(i).0) as u8).collect();
        let wave_speed = air.reference_wave_speed();
        let rain_share = (0..n)
            .map(|i| rain_share(grid.lat_lon(i).0, wave_speed, setup.omega, setup.radius_m))
            .collect();
        let rain_kernel = rain_kernel(wave_speed, setup.omega, setup.radius_m);
        let mut model = PreviewModel {
            timing: Timing::default(),
            clock: Lap::start(),
            unhealthy: None,
            advection: Advection::new(&grid),
            capacity: zeros(),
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
            t_prev: zeros(),
            t_air: Vec::new(),
            adv_c: zeros(),
            spd: zeros(),
            supply: zeros(),
            conv: zeros(),
            conv_tmp: zeros(),
            snowfall: zeros(),
            runoff: zeros(),
            moc_log: [0.0; 13],
            cloud: zeros(),
            rain_band,
            rain_share,
            rain_kernel,
            rain_t: vec![0.0; RAIN_BANDS],
            cloud_kind: vec![0; n],
            cre_band: vec![0.0; RAIN_BANDS],
            cre_sum: vec![0.0; RAIN_BANDS],
            zeros: zeros(),
            out_circulation: std::array::from_fn(|_| zeros()),
            solver: match crate::knob::get("ANISO") {
                Some(a) => {
                    let a = a[0];
                    Solver::with_operator(&grid, move |g| crate::ops::Stencil::anisotropic(g, a))
                }
                None => Solver::new(&grid),
            },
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
        let with_salt = carry_len(model.grid.n()) + salt_len(model.grid.n());
        if carry.len() == with_salt {
            model.circulation.restore_salt(
                &model.grid,
                &model.setup,
                &model.ledger.means,
                &carry[carry_len(model.grid.n())..],
            );
        } else {
            model
                .circulation
                .overturning_mut()
                .set_ice(&model.state.ice);
        }
        if carry.len() == carry_len(model.grid.n()) || carry.len() == with_salt {
            let (rain, rest) = carry[..carry_len(model.grid.n())].split_at(n);
            let (supply, rest) = rest.split_at(n);
            let (anvils, psi) = rest.split_at(RAIN_BANDS);
            model.lh_rain.copy_from_slice(rain);
            model.supply.copy_from_slice(supply);
            model.cre_sum.copy_from_slice(anvils);
            model.air.set_psi_d(psi);
        }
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

    /// The air of the boundary layer over open water (loop switch BL):
    /// u·∇T_b − K∇²T_b = (T_s − T_b) / τ, τ = h / (C_H |U|), with the air of
    /// land and ice cells fixed. Gauss-Seidel sweeps from the last solution.
    fn air_over_sea(&mut self, h_m: f64, k_m2: f64, sweeps: usize) {
        let s = &self.setup;
        let st = &self.state;
        let n = self.grid.len();
        if self.t_air.len() != n {
            self.t_air = st.temperature.clone();
        }
        let wind = self.air.wind();
        let r = s.radius_m;
        for _ in 0..sweeps {
            for i in 0..n {
                if s.land[i] || st.ice[i] > 0.0 {
                    self.t_air[i] = st.temperature[i];
                    continue;
                }
                let ci = self.grid.center(i);
                let u = wind[i];
                let speed =
                    (u[0] * u[0] + u[1] * u[1] + u[2] * u[2] + s.params.gust_m_s.powi(2)).sqrt();
                let relax = s.params.exchange * speed / h_m;
                let a = self.grid.area(i) * r * r;
                let (mut num, mut den) = (relax * st.temperature[i], relax);
                for e in self.grid.edges(i) {
                    let j = e.neighbor as usize;
                    let cj = self.grid.center(j);
                    let d = crate::grid::normalize([cj[0] - ci[0], cj[1] - ci[1], cj[2] - ci[2]]);
                    let uj = wind[j];
                    let um = [
                        0.5 * (u[0] + uj[0]),
                        0.5 * (u[1] + uj[1]),
                        0.5 * (u[2] + uj[2]),
                    ];
                    let un = um[0] * d[0] + um[1] * d[1] + um[2] * d[2];
                    let w = (-un).max(0.0) * e.length * r / a + k_m2 * e.length / (e.distance * a);
                    num += w * self.t_air[j];
                    den += w;
                }
                self.t_air[i] = num / den;
            }
        }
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
        self.clock.lap(&mut self.timing, "Sea ice", EACH_STEP);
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
        let r2 = s.radius_m * s.radius_m;
        let deep_c = self.circulation.deep_capacity();
        // The heat of the sea, in J, and the heat that went to the frozen
        // cells, in W.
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
        // A global fixer takes the heat that the numerics of the transport
        // made out of the open water, the same in each cell, so the
        // transport keeps the heat (the global energy fixer of CAM, Neale et
        // al. 2010).
        {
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
    #[allow(clippy::needless_range_loop)]
    fn start_water(&mut self) {
        let n = self.grid.len();
        self.sea_level_air();
        self.update_eddy_diffusivity();
        let s = &self.setup;
        // A warm anomaly of land counts by the depth of the mixed layer,
        // which reaches the lifting condensation level, 125 m (T − T_d) =
        // 25 m (100 − RH%) (Lawrence 2005): deep over dry air and shallow
        // over moist air.
        {
            let warm: Vec<f64> = (0..n)
                .map(|i| {
                    if s.land[i] {
                        let q = water::humidity_at_height(
                            self.moisture.humidity[i],
                            s.height_m[i],
                            s.humidity_scale_m,
                        );
                        let t = self.lap[i] - s.lapse * s.height_m[i];
                        let rh =
                            (q / saturation(t, s.atmosphere.surface_pressure_pa).0).clamp(0.0, 1.0);
                        (2500.0 * (1.0 - rh) / LCL_REFERENCE_M)
                            .clamp(LAND_WEIGHT_MIN, LAND_WEIGHT_MAX)
                    } else {
                        1.0
                    }
                })
                .collect();
            let cold = vec![1.0; n];
            self.air.set_weight(&self.grid, &warm, &cold);
        }
        // The latent heating of the rain forces the damped mode (Gill 1980),
        // as the equivalent temperature τ L_v P g / (c_p p_s), with τ the
        // damping time of the interface of the damped mode.
        {
            let p = &s.params;
            let memory = RAIN_HEAT_MEMORY_DAYS * DAY_S;
            let tau = crate::air::damping_time_s(s);
            let k = tau * p.lv * s.gravity / (p.cp * s.atmosphere.surface_pressure_pa);
            let a = (s.dt / memory.max(s.dt)).min(1.0);
            for (m, r) in self.lh_rain.iter_mut().zip(&self.moisture.rain) {
                *m += a * (r - *m);
            }
            let heat: Vec<f64> = self.lh_rain.iter().map(|r| k * r).collect();
            self.air.set_mode_heat(&heat);
        }
        self.clock.lap(&mut self.timing, "Sunlight", EACH_STEP);
        self.air.step(&self.grid, s, &self.lap);
        self.clock.lap(&mut self.timing, "Air", EACH_STEP);
        self.humidity.prepare(&self.grid, s, self.air.wind_q());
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
        // The warm sector of the cloud of the inversion after Juckes (2000):
        // the free air follows the moist adiabat of surface air with the
        // mean moist static energy plus half its standard deviation, the
        // deviation a mixing length times the meridional gradient of the
        // zonal mean (Frierson et al. 2006).
        let mut warm_h = vec![0.0; RAIN_BANDS];
        {
            let mut sums = vec![[0.0; 2]; RAIN_BANDS];
            for (i, &k) in self.rain_band.iter().enumerate() {
                let a = self.grid.area(i);
                let t = self.state.temperature[i];
                let h = p.cp * t + p.lv * EIS_HUMIDITY * saturation(t, ps).0;
                sums[usize::from(k)][0] += a * h;
                sums[usize::from(k)][1] += a;
            }
            let mean: Vec<f64> = sums.iter().map(|x| x[0] / x[1].max(1e-30)).collect();
            let dy = 2f64.to_radians() * s.radius_m;
            for k in 0..RAIN_BANDS {
                let (lo, hi) = (k.saturating_sub(1), (k + 1).min(RAIN_BANDS - 1));
                if sums[lo][1] > 0.0 && sums[hi][1] > 0.0 && hi > lo {
                    let grad = (mean[hi] - mean[lo]) / ((hi - lo) as f64 * dy);
                    warm_h[k] = 0.5 * WARM_SECTOR_MIXING_KM * 1000.0 * grad.abs();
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
            let (qs, dqs) = saturation(w * band + (1.0 - w) * t - lift, ps);
            // The cloud keeps the temperature of the cell.
            let qs_cloud = saturation(t - lift, ps).0;
            let upslope = dot(wind[i], s.slope[i]);
            let qs = water::lifted_saturation(p, qs, dqs, upslope, s.lapse);
            let column = s.column(i);
            let supply = self.supply[i];
            // The air rises dry-adiabatically by `rain_lift_m` for the relative
            // humidity of the rain.
            let cooling = s.gravity / p.cp * p.rain_lift_m;
            let qs_top = qs * (-dqs / qs * cooling).exp();
            let precip = water::precipitation(p, q, qs, qs_top, supply, s.land[i], column, s.dt);
            let rise = upslope - p.boundary_layer_m * divergence[i];
            self.precip[i] = precip;
            self.moisture.rain[i] = precip;
            self.cloud[i] = water::cloud_cover(p, q / qs_cloud, rise, precip);
            self.cloud_kind[i] =
                u8::from(water::convective_cloud(p, precip) >= self.cloud[i] && precip > 0.0);
            // The low cloud of the sea follows the estimated inversion
            // strength of Wood and Bretherton (2006): EIS = LTS − Γ_m^850
            // (z700 − LCL) (their Eqs. 4-6), and CF = 0.14 + 0.060 EIS (their
            // Sect. 3), up to a largest value. The free air at 700 hPa is on
            // the moist adiabat of air at a relative humidity (Emanuel, Neelin
            // and Bretherton 1994), from the air of the warm sector (Juckes
            // 2000) blended with the band temperature of the weak temperature
            // gradient by its share. The LCL is 125 m/K (T − T_d), with
            // T − T_d = (100 − RH%)/5 K (Lawrence 2005).
            if !s.land[i] {
                let rh = EIS_HUMIDITY;
                // The temperature of air at `rh` with the moist static energy
                // of the warm sector.
                let local = {
                    let h = p.cp * t
                        + p.lv * rh * saturation(t, ps).0
                        + warm_h[usize::from(self.rain_band[i])];
                    let mut x = t;
                    for _ in 0..6 {
                        let (q, dq) = saturation(x, ps);
                        x -= (p.cp * x + p.lv * rh * q - h) / (p.cp + p.lv * rh * dq);
                    }
                    x
                };
                let t0 = w * band + (1.0 - w) * local;
                let start = moist_start(t0, rh, ps, p.cp, p.lv);
                let ra = p.gas_constant;
                let top = 70_000.0_f64.min(ps);
                let t700 = theta_700(start, ps, ra, p.cp, p.lv) * (top / 100_000.0).powf(ra / p.cp);
                let theta_s = t * (100_000.0 / ps).powf(ra / p.cp);
                let lts = t700 * (100_000.0 / top).powf(ra / p.cp) - theta_s;
                let g = s.gravity;
                let z700 = ra * t / g * (ps / top).ln();
                let rh0 = (q / qs_cloud).clamp(0.0, 1.0);
                let lcl = LCL_PER_K_M * (100.0 - 100.0 * rh0) / 5.0;
                let tm = 0.5 * (t + t700);
                let qm = saturation(tm, 85_000.0).0;
                let rv = ra / 0.622;
                let gamma = g / p.cp
                    * (1.0
                        - (1.0 + p.lv * qm / (ra * tm))
                            / (1.0 + p.lv * p.lv * qm / (p.cp * rv * tm * tm)));
                let eis = lts - gamma * (z700 - lcl).max(0.0);
                let low = (0.14 + 0.060 * eis).clamp(0.0, EIS_LOW_MAX);
                let c = self.cloud[i];
                if low > c {
                    self.cloud_kind[i] = 2;
                }
                self.cloud[i] = c.max(low);
            }
        }
    }

    /// Advances the run by one step.
    #[allow(clippy::needless_range_loop)]
    pub fn step(&mut self) {
        self.clock = Lap::start();
        let n = self.grid.len();
        let dt = self.setup.dt;
        let t0 = self.ledger.step as f64 * dt;
        insolation(&self.setup.sky, &self.grid, t0, dt, &mut self.sun);
        self.t_prev.copy_from_slice(&self.state.temperature);
        if let Some(v) = crate::knob::get("VABS") {
            // Lacis and Hansen (1974), Eq. 21: the water vapor absorbs the
            // share 2.9 y / ((1 + 141.5 y)^0.635 + 5.925 y) of the light, with
            // the vapor path y in cm times the magnification M.
            let (dry, m) = (v[0], v[1]);
            let n = self.grid.len();
            let s = &mut self.setup;
            s.absorption.resize(n, 0.0);
            for i in 0..n {
                let mass = if s.land[i] { s.air_mass[i] } else { 1.0 };
                let qz = water::humidity_at_height(
                    self.moisture.humidity[i],
                    s.height_m[i],
                    s.humidity_scale_m,
                );
                let y = m * qz * s.column(i) / 10.0;
                let w = 2.9 * y / ((1.0 + 141.5 * y).powf(0.635) + 5.925 * y);
                s.absorption[i] = dry * mass + w;
            }
        }
        let bl = crate::knob::get("BL");
        if let Some(b) = &bl {
            self.air_over_sea(b[0], b[1], b.get(2).copied().unwrap_or(4.0) as usize);
        }
        self.start_water();
        self.clock.lap(&mut self.timing, "Rain", EACH_STEP);
        let s = &self.setup;
        let st = &mut self.state;
        let p = s.params.clone();
        let ps = s.atmosphere.surface_pressure_pa;
        let (mut absorbed, mut outgoing) = (0.0, 0.0);
        let mut clear = [0.0; 3];
        // The infrared that the anvils of each band of the step before give
        // to the air: each band gives its sum to the bands within the
        // deformation radius, in proportion to their area and the kernel,
        // so the heating is conserved.
        {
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
            let ir_rh = infrared_humidity(q, ts, ps);
            let lw = s.longwave_at(ir_rh);
            let optics = s.optics(st, i, cloud, self.moisture.canopy[i]);
            let albedo = optics.albedo;
            // Each kind of cloud has its top: the convective cloud at the
            // fixed anvil temperature (Hartmann and Larson 2002), the cloud
            // of the stability at the inversion (Wood 2012), the cloud of the
            // humidity at `cloud_top_m`. The anvil keeps the infrared of the
            // cloud at `cloud_top_m` over its cell, and its extra heating
            // goes to the air of the band, within the equatorial deformation
            // radius, as the weak temperature gradient spreads the heating
            // of the free troposphere (Sobel and Bretherton 2000).
            let band_k = usize::from(self.rain_band[i]);
            let mut toa = None;
            let (olr, dolr) = match self.cloud_kind[i] {
                1 => {
                    let tc = ts - s.lapse * p.cloud_top_m;
                    if ANVIL_TOP_K < tc {
                        let top = lw.cloudy_olr_top(ts, cloud, ANVIL_TOP_K, 0.0);
                        let mid = lw.cloudy_olr(ts, cloud);
                        self.cre_sum[band_k] += (mid.0 - top.0) * self.grid.area(i);
                        toa = Some(top.0);
                        mid
                    } else {
                        lw.cloudy_olr(ts, cloud)
                    }
                }
                2 => lw.cloudy_olr_top(ts, cloud, ts - s.lapse * LOW_CLOUD_TOP_M, 1.0),
                _ => lw.cloudy_olr(ts, cloud),
            };
            let olr_toa = toa.unwrap_or(olr);
            let olr = olr - self.cre_band[band_k];
            let area = self.grid.area(i);
            absorbed += self.sun[i] * (1.0 - albedo) * area;
            outgoing += olr_toa * area;
            // The clear sky also opens the window of the surface below.
            let clear_albedo = s.optics(st, i, 0.0, self.moisture.canopy[i]).albedo;
            clear[0] += self.sun[i] * area;
            clear[1] += self.sun[i] * (1.0 - clear_albedo) * area;
            clear[2] += (lw.cloudy_olr(ts, 0.0).0 - olr_toa) * area;
            let (qs, dqs) = saturation(t, ps);
            let rh_d = crate::knob::or("MSE_RH", p.relative_humidity);
            self.h[i] = p.cp * t + p.lv * rh_d * qs;
            self.dh[i] = p.cp + p.lv * rh_d * dqs;
            // The ground and the floes have their own balance, so only open
            // water adds to the heat capacity of the air.
            let surface = if s.land[i] || ice > 0.0 {
                0.0
            } else {
                p.ocean_capacity
            };
            let mut net = self.sun[i] * (1.0 - albedo) - olr;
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
                    clear[2] += a * (s.window_at(&lw, p.melting_k, ts, 0.0).0 - w) * area;
                    self.ground_a[i] = f64::INFINITY;
                    self.ground_r[i] = flux + w;
                    self.ground_f[i] = fa + wa;
                } else {
                    net += a * (flux + fg * ri / ai);
                    diag += a * (-fa + fg * (fa + wa) / ai);
                    outgoing += a * w * area;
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
                let (flux, fg, fa) = s.ground_flux_at(&lw, p.freezing_k, ts, 1.0, cloud);
                let (w, wg, wa) = s.window_at(&lw, p.freezing_k, ts, cloud);
                let (w_clear, wg_clear, _) = s.window_at(&lw, p.freezing_k, ts, 0.0);
                let rl = water - flux - w;
                // The new ice of the step closes the leads up to the largest
                // share, at the thickness h0.
                let closes = -dt * (1.0 - a) * rl
                    >= (p.max_ice_fraction - a) * p.new_ice_m * p.ice_density * p.fusion;
                if rl < 0.0 && closes {
                    // In a closed pack, new ice covers the leads that lose
                    // heat, with thicknesses spread evenly from 0 to h0 and
                    // no snow (Thorndike et al. 1975; Hibler 1979). Its
                    // surface has no heat capacity, as the surface of the
                    // floes. With the conductance k_i / h of the ice and c of
                    // the air, the mean over h of the flux k rl / (k + c) is
                    // E rl with E = ln(1 + x) / x and x = c h0 / k_i, and the
                    // mean of 1 / (k + c) is (1 - E) / c.
                    let c = fg + wg;
                    let x = c * p.new_ice_m / p.ice_conductivity;
                    let e = lead_share(x);
                    let inv = (1.0 - e) / c;
                    // The window flux leaves the mean cooled surface of
                    // the new ice.
                    let cooled = rl * inv;
                    outgoing += (1.0 - a) * (w + wg * cooled) * area;
                    clear[2] += (1.0 - a) * (w_clear + wg_clear * cooled - w - wg * cooled) * area;
                    net += (1.0 - a) * (flux + fg * rl * inv - water);
                    diag += (1.0 - a) * (-fa + fg * (fa + wa) * inv);
                    self.lead_q[i] = -(1.0 - a) * e * rl;
                    self.lead_dq[i] = (1.0 - a) * e * (fa + wa);
                } else {
                    outgoing += (1.0 - a) * w * area;
                    clear[2] += (1.0 - a) * (w_clear - w) * area;
                    net += (1.0 - a) * (flux - water);
                    diag -= (1.0 - a) * fa;
                    self.lead_q[i] = -(1.0 - a) * rl;
                    self.lead_dq[i] = (1.0 - a) * (fa + wa);
                }
            }
            self.diag[i] = diag;
            self.rhs[i] = net;
        }
        self.clock
            .lap(&mut self.timing, "Radiation and surface", EACH_STEP);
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
        self.clock.lap(&mut self.timing, "Heat solve", EACH_STEP);
        {
            let z = self.air.zonal();
            self.circulation.add_eddy(&self.grid, s, &z.u1, &z.u2);
        }
        let latent = p.ice_density * p.fusion;
        let wind = self.air.wind();
        let layer_u = self.air.layer_u();
        let mo = &mut self.moisture;
        for i in 0..n {
            let mut t = st.temperature[i] + self.delta[i];
            let precip = self.precip[i];
            // The wind of the surface fluxes adds the speed of the synoptic
            // eddies: the Eady growth rate 0.31 f (u1 - u2) / (N H) (Eady
            // 1949; Lindzen and Farrell 1980) times the mixing length L
            // (Prandtl; Held and Larichev 1996). With N H / f = L_R, that is
            // 0.31 (u1 - u2) L / L_R, and L / L_R = min(1, 1.6 |f| / f45) as
            // in the zonal model.
            let speed = {
                let speed = dot(wind[i], wind[i]).sqrt();
                let lat = self.grid.lat_lon(i).0;
                let [u1, u2] = layer_u[i];
                let f = 2.0 * s.omega * lat.sin();
                let shear = ((u1 - u2) * (f * lat).signum()).max(0.0);
                let ratio = (1.6 * f.abs() / (std::f64::consts::SQRT_2 * s.omega.abs())).min(1.0);
                let u = 0.31 * shear * ratio;
                (speed * speed + u * u).sqrt()
            };
            self.spd[i] = speed;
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
                let sst = if ice > 0.0 { p.freezing_k } else { t };
                let mut rate = water::evaporation_rate(&p, speed, 1.0 - a, s.evaporation_factor);
                let mut qs = saturation(sst, ps).0;
                {
                    let f = crate::knob::or("EHACK", 1.0);
                    let lat = self.grid.lat_lon(i).0.to_degrees().abs();
                    if (25.0..50.0).contains(&lat) {
                        rate *= f;
                    }
                }
                if bl.is_some() {
                    let ratio = saturation(self.t_air[i].min(st.temperature[i]), ps).0
                        / saturation(st.temperature[i], ps).0;
                    rate *= ratio;
                    qs /= ratio;
                }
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
        self.clock.lap(&mut self.timing, "Surface", EACH_STEP);
        self.transport_heat();
        self.clock
            .lap(&mut self.timing, "Heat transport", EACH_STEP);
        self.transport_ocean_heat();
        self.clock.lap(&mut self.timing, "Ocean", EACH_STEP);
        // Loop dump (for removal): the yearly mean heat that the sea brings
        // to the open water, W/m².
        if let Ok(path) = std::env::var("ISOTHERM_DUMP_OHF") {
            let end = (self.ledger.step + 1) % u64::from(crate::STEPS_PER_YEAR) == 0;
            let psi: Vec<f64> = self
                .circulation
                .streamfunction()
                .iter()
                .map(|x| x / 1e6)
                .collect();
            crate::knob::dump_year(
                &path,
                &self.grid,
                &self.setup.land,
                end,
                &["ohf", "psi"],
                &[&self.h, &psi],
            );
        }
        self.bound_sea_evaporation();
        self.transport_humidity();
        if let Ok(path) = std::env::var("ISOTHERM_DUMP_PE") {
            let e: Vec<f64> = self.evap.iter().map(|x| x * DAY_S).collect();
            let rain: Vec<f64> = self.precip.iter().map(|x| x * DAY_S).collect();
            let ro: Vec<f64> = self.runoff.iter().map(|x| x * DAY_S).collect();
            let step = self.ledger.step + 1;
            let end = step % u64::from(crate::STEPS_PER_YEAR) == 0;
            crate::knob::dump_year(
                &path,
                &self.grid,
                &self.setup.land,
                end,
                &["evap", "rain", "runoff"],
                &[&e, &rain, &ro],
            );
        }
        if let Ok(path) = std::env::var("ISOTHERM_DUMP_EVAP") {
            let n = self.grid.len();
            let ps = self.setup.atmosphere.surface_pressure_pa;
            let deficit: Vec<f64> = (0..n)
                .map(|i| {
                    let qs = saturation(self.state.temperature[i], ps).0;
                    1.0 - self.moisture.humidity[i] / qs
                })
                .collect();
            let e: Vec<f64> = self.evap.iter().map(|x| x * DAY_S).collect();
            let c: Vec<f64> = self.conv.iter().map(|x| x * DAY_S).collect();
            let sp: Vec<f64> = self.supply.iter().map(|x| x * DAY_S).collect();
            let adv: Vec<f64> = self.adv_c.iter().map(|x| x * DAY_S).collect();
            let rain: Vec<f64> = self.precip.iter().map(|x| x * DAY_S).collect();
            let tb: Vec<f64> = (0..n)
                .map(|i| {
                    self.state.temperature[i]
                        - self
                            .t_air
                            .get(i)
                            .copied()
                            .unwrap_or(self.state.temperature[i])
                })
                .collect();
            let step = self.ledger.step + 1;
            let end = step % u64::from(crate::STEPS_PER_YEAR) == 0;
            crate::knob::dump_fields(
                &path,
                &self.grid,
                self.ledger.month(),
                end,
                &[
                    "evap", "capped", "conv", "supply", "deficit", "dtb", "adv", "rain", "speed",
                ],
                &[
                    &e,
                    &self.capped,
                    &c,
                    &sp,
                    &deficit,
                    &tb,
                    &adv,
                    &rain,
                    &self.spd,
                ],
            );
        }
        self.clock.lap(&mut self.timing, "Vapor", EACH_STEP);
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
            out_q[i] = water::humidity_at_height(mo.humidity[i], s.height_m[i], s.humidity_scale_m)
                * 1000.0;
            // The humidity 2 m above the ground has the same profile of the
            // surface layer as the screen temperature: the share 1 − w of the
            // surface humidity `q + E r_a / ρ_a`, with the resistance of the
            // air `r_a = ρ_a c_p / k_g` (Geleyn 1988; ECMWF IFS Part IV, the
            // 2 m humidity from the profile functions of the temperature).
            if s.land[i] && self.evap[i] > 0.0 {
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
        self.circulation.overturning_mut().add_fresh(
            s,
            &self.precip,
            &self.evap,
            &self.runoff,
            &self.state.ice,
        );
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
        self.clock.lap(&mut self.timing, "Output", EACH_STEP);
        if (self.ledger.step + 1).is_multiple_of(u64::from(STEPS_PER_MONTH)) {
            self.circulation
                .overturning_month_end(&self.grid, s, &self.ledger.means);
            {
                // Loop print of the overturning, once a year.
                let (g, c, st) = (&self.grid, &self.circulation, &self.state);
                let heat = |lat, lo0, lo1| {
                    c.northward_heat(g, s, &st.temperature, &st.deep, lat, lo0, lo1) / 1e15
                };
                let m = c.overturning();
                let [north, south] = m.total();
                let row = [
                    north / 1e6,
                    south / 1e6,
                    m.northward(g, s, 26.0, 260.0, 360.0) / 1e6,
                    heat(0.0, 0.0, 360.0),
                    heat(26.0, 0.0, 360.0),
                    heat(40.0, 0.0, 360.0),
                    heat(26.0, 260.0, 360.0),
                    (m.region(g, s, [45.0, 66.0], [270.0, 360.0])[0]
                        + m.region(g, s, [45.0, 66.0], [0.0, 60.0])[0]
                        + m.region(g, s, [66.0, 82.0], [330.0, 360.0])[0]
                        + m.region(g, s, [66.0, 82.0], [0.0, 20.0])[0])
                        / 1e6,
                    m.region(g, s, [45.0, 66.0], [120.0, 250.0])[0] / 1e6,
                    m.region(g, s, [45.0, 65.0], [300.0, 360.0])[1],
                    m.region(g, s, [45.0, 60.0], [150.0, 230.0])[1],
                    m.region(g, s, [65.0, 90.0], [0.0, 360.0])[1],
                    m.region(g, s, [-40.0, 40.0], [0.0, 360.0])[1],
                ];
                for (sum, v) in self.moc_log.iter_mut().zip(row) {
                    *sum += v / 12.0;
                }
                if self.ledger.month() == 11 {
                    let l = self.moc_log;
                    eprintln!(
                        "moc sinkN {:.1} sinkS {:.1} Sv, atl26 {:.1} Sv, OHT 0 {:.2} 26N {:.2} 40N {:.2} atl26 {:.2} PW, sinkA {:.1} sinkP {:.1} sinkArc {:.1} Sv, SSS NAtl {:.2} NPac {:.2} Arctic {:.2} 40S-40N {:.2}",
                        l[0],
                        l[1],
                        l[2],
                        l[3],
                        l[4],
                        l[5],
                        l[6],
                        l[7],
                        l[8],
                        l[0] - l[7] - l[8],
                        l[9],
                        l[10],
                        l[11],
                        l[12]
                    );
                    eprintln!(
                        "moc deep north 26N west 260-288 {:.1} interior 288-360 {:.1} Sv; 45N west 290-310 {:.1} rest 310-360 {:.1} Sv",
                        m.northward(g, s, 26.0, 260.0, 288.0) / 1e6,
                        m.northward(g, s, 26.0, 288.0, 360.0) / 1e6,
                        m.northward(g, s, 45.0, 290.0, 310.0) / 1e6,
                        m.northward(g, s, 45.0, 310.0, 360.0) / 1e6,
                    );
                    let fresh = |lat, lon| m.region(g, s, lat, lon)[2] / 1000.0;
                    eprintln!(
                        "moc fresh m/yr NAtl {:.2} NPac {:.2} STAtl {:.2} STPac {:.2} Arctic {:.2}",
                        fresh([45.0, 65.0], [300.0, 360.0]),
                        fresh([45.0, 60.0], [150.0, 230.0]),
                        fresh([20.0, 40.0], [290.0, 340.0]),
                        fresh([20.0, 40.0], [180.0, 230.0]),
                        fresh([65.0, 90.0], [0.0, 360.0]),
                    );
                    let sv = |lat, lon| m.region(g, s, lat, lon)[3];
                    eprintln!(
                        "moc P-E-R Sv Atl {:.2} (30S-65N, 290-20E) Pac {:.2} (30S-65N 120-290E) Ind {:.2} (30S-30N 20-120E) Arctic {:.2} NAtl45 {:.2} NPac45 {:.2}",
                        sv([-30.0, 65.0], [290.0, 360.0]) + sv([-30.0, 65.0], [0.0, 20.0]),
                        sv([-30.0, 65.0], [120.0, 290.0]),
                        sv([-30.0, 30.0], [20.0, 120.0]),
                        sv([65.0, 90.0], [0.0, 360.0]),
                        sv([45.0, 65.0], [290.0, 360.0]) + sv([45.0, 65.0], [0.0, 20.0]),
                        sv([45.0, 65.0], [120.0, 250.0]),
                    );
                    self.moc_log = [0.0; 13];
                    self.circulation.overturning_mut().clear_log();
                }
            }
            self.circulation
                .month_end_from(&self.grid, s, &self.ledger.means);
            self.clock
                .lap(&mut self.timing, "Ocean currents", EACH_MONTH);
            self.humidity.month_end(&self.grid, s, &self.ledger.means);
        }
        self.ledger.add_energy(absorbed, outgoing);
        self.ledger
            .add_clear(clear[0], clear[1], outgoing + clear[2]);
        let (state, moisture, air) = (&self.state, &self.moisture, &self.air);
        let mut why = None;
        self.ledger.end_step(self.grid.areas(), || {
            why = state
                .unhealthy()
                .or_else(|| moisture.unhealthy())
                .or_else(|| (!air.is_healthy()).then_some("The winds went out of range."));
            why.is_none()
        });
        if why.is_some() {
            self.unhealthy = why;
        }
        self.clock.lap(&mut self.timing, "Means", EACH_STEP);
    }

    /// The times of the parts of the steps so far.
    pub fn timing(&self) -> &Timing {
        &self.timing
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
        let f = crate::knob::or("ADV", 1.0);
        if f != 1.0 {
            let psi: Vec<f64> = self.air.psi().iter().map(|x| x * f).collect();
            self.advection.prepare(&self.grid, &psi, substeps);
        } else {
            self.advection.prepare(&self.grid, self.air.psi(), substeps);
        }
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
        for i in 0..self.grid.len() {
            self.capped[i] = 0.0;
            if s.land[i] || st.ice[i] > 0.0 {
                continue;
            }
            let dqs = saturation(st.temperature[i], s.atmosphere.surface_pressure_pa).1;
            // The energy A = Rn − G of Priestley and Taylor (1972): a
            // mixed layer that cools in the step gives its heat to A.
            let capacity = s.air_capacity + p.ocean_capacity;
            let given = capacity * (self.t_prev[i] - st.temperature[i]) / s.dt;
            let available = self.surface_light[i] + self.h[i] + given.max(0.0);
            let most = water::equilibrium_evaporation(p, dqs, available);
            let excess = self.evap[i] - most;
            if excess > 0.0 {
                mo.humidity[i] = (mo.humidity[i] - s.dt * excess / s.column(i)).max(0.0);
                self.evap[i] = most;
                self.capped[i] = 1.0;
            }
        }
    }

    /// Carries the humidity with the wind of the step, and diffuses it in
    /// flux form with the moist eddy diffusivity of each cell.
    #[allow(clippy::needless_range_loop)]
    fn transport_humidity(&mut self) {
        let s = &self.setup;
        self.supply.copy_from_slice(&self.moisture.humidity);
        self.humidity
            .advect(&self.grid, &s.air_mass, s.dt, &mut self.moisture.humidity);
        for i in 0..self.grid.len() {
            self.adv_c[i] = s.column(i) * (self.moisture.humidity[i] - self.supply[i]) / s.dt;
        }
        // Explicit diffusion in flux form, with the moist eddy diffusivity
        // `D_m` of Armour et al. (2019, Sect. 2c) on the flux
        // (p_s/g) D_m ∇q, in the form K_q ∇(m q) of the column m = ρ H_q.
        // Its latitude shape is the diffusivity of the mixing length,
        // K = σ L² (Green 1970; Stone 1972; Held and Larichev 1996), with the
        // Eady growth rate σ ~ f (u1 − u2) and L = min(L_R, 1.6 L_R45)
        // ~ 1 / max(|f|, f45 / 1.6), as in the zonal model, by 5° band, over
        // its largest value in the hemisphere, to the power of the vapor
        // exponent.
        let n = self.grid.len();
        let qd_shape = {
            let mut zt = [[0.0f64; 2]; 36];
            for i in 0..n {
                let lat = self.grid.lat_lon(i).0.to_degrees();
                let k = ((lat + 90.0) / 5.0).clamp(0.0, 35.0) as usize;
                let a = self.grid.area(i);
                let [u1, u2] = self.air.layer_u()[i];
                let f = (2.0 * s.omega * lat.to_radians().sin()).abs();
                let f_cap = std::f64::consts::SQRT_2 * s.omega.abs() / 1.6;
                let shear = ((u1 - u2) * s.omega.signum()).max(0.0);
                let x = f * shear / f.max(f_cap).powi(2);
                zt[k][0] += a * x;
                zt[k][1] += a;
            }
            vapor_shape(&zt, s.params.vapor_exponent)
        };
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
                let pg = s.atmosphere.surface_pressure_pa / s.gravity;
                let g = {
                    let x = ((lat + 90.0) / 5.0).clamp(0.0, 36.0);
                    let k = (x.floor() as usize).min(35);
                    let w = x - k as f64;
                    ((1.0 - w) * qd_shape[k] + w * qd_shape[k + 1]).sqrt()
                };
                let season = {
                    let x = crate::knob::or("VQ_SEASON", 0.0);
                    if x > 0.0 {
                        let h = usize::from(lat < 0.0);
                        (self.eddy[h] / s.base_diffusivity).powf(x)
                    } else {
                        1.0
                    }
                };
                let flat = crate::knob::or("VQ_FLAT", 0.0);
                let g2 = (1.0 - flat) * g * g + flat;
                let kq = VAPOR_DIFFUSIVITY * pg / s.column_kg * g2 * season;
                let over = s.air_mass[i].min(s.air_mass[j]) / s.air_mass[i];
                let r = kq / (s.radius_m * s.radius_m) * e.length
                    / (e.distance * self.grid.area(i))
                    * over;
                rate[k] = r;
                sum += r;
            }
            worst = worst.max(sum * s.dt);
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
        }
        // Smooth the convergence by conservative passes between neighbors.
        for _ in 0..CONVERGENCE_SMOOTH_PASSES {
            self.conv_tmp.copy_from_slice(&self.conv);
            for i in 0..self.grid.len() {
                let ai = self.grid.area(i);
                let mut d = 0.0;
                for e in self.grid.edges(i) {
                    let j = e.neighbor as usize;
                    let w = ai.min(self.grid.area(j)) / ai;
                    d += CONVERGENCE_SMOOTH_WEIGHT * w * (self.conv_tmp[j] - self.conv_tmp[i]);
                }
                self.conv[i] = self.conv_tmp[i] + d;
            }
        }
        // Only the share of the evaporation of a land cell with no
        // convergence that falls in the cell where it evaporates counts: the
        // recycling ratio E L / (E L + 2 F) of Trenberth (1999), with
        // the length L of the cell and the vapor flux F = W |u| through it.
        // Deep convection needs the convergence of the large-scale flow (Kuo
        // 1965), so in a diverging column the rest of the evaporation leaves
        // with the air. The cut holds by the share of the weak temperature
        // gradient, the regime of deep convection.
        let wind = self.air.wind();
        for i in 0..self.grid.len() {
            let e = self.evap[i];
            let cut = s.land[i] && (self.conv[i] <= 0.0 || crate::knob::or("RECYC_ALL", 0.0) > 0.0);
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
            let w = self.rain_share[i];
            let share = w * share + (1.0 - w);
            self.supply[i] = self.conv[i] + share * e;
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

    /// The reason of a run that the check of a month ended.
    pub fn failure(&self) -> Option<String> {
        self.unhealthy.map(str::to_owned)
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
        air.extend_from_slice(&self.lh_rain);
        air.extend_from_slice(&self.supply);
        air.extend_from_slice(&self.cre_sum);
        air.extend_from_slice(self.air.psi_parts().0);
        air.extend_from_slice(&self.circulation.overturning().carry());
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
        let mut air_state = std::mem::take(&mut state.air);
        let carry = untag_air(&mut air_state, n);
        let water = std::mem::take(&mut state.water);
        let (state, ledger) = state.into_parts(grid.len())?;
        let setup = Setup::new(world, &grid, params);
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
            carry,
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
            &self.lh_rain,
            &self.supply,
            &self.conv,
            &self.conv_tmp,
            &self.zeros,
            &self.cre_band,
            &self.cre_sum,
        ]
        .iter()
        .map(|v| v.capacity())
        .chain(self.out_circulation.iter().map(Vec::capacity))
        .sum::<usize>();
        let own = f64s * 8
            + self.water.capacity() * size_of::<Water>()
            + self.frozen.capacity()
            + self.rain_band.capacity()
            + self.cloud_kind.capacity();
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
    fn the_timing_counts_each_part_of_each_step_once_and_the_currents_once_a_month() {
        let mut model = ocean();
        let start = std::time::Instant::now();
        model.run(u64::from(STEPS_PER_MONTH));
        let wall = start.elapsed().as_secs_f64();
        let parts = model.timing().parts();
        let names: Vec<&str> = parts.iter().map(|p| p.name).collect();
        assert_eq!(
            names,
            [
                "Sunlight",
                "Air",
                "Rain",
                "Radiation and surface",
                "Heat solve",
                "Surface",
                "Heat transport",
                "Sea ice",
                "Ocean",
                "Vapor",
                "Output",
                "Means",
                "Ocean currents",
            ]
        );
        for part in parts {
            assert!(!part.gpu);
            let (count, per_year) = if part.name == "Ocean currents" {
                (1, EACH_MONTH)
            } else {
                (u64::from(STEPS_PER_MONTH), EACH_STEP)
            };
            assert_eq!(
                (part.count, part.per_year),
                (count, per_year),
                "{}",
                part.name
            );
        }
        let timed: f64 = parts.iter().map(|p| p.seconds).sum();
        assert!(timed > 0.0 && timed <= wall, "{timed} s of {wall} s");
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
