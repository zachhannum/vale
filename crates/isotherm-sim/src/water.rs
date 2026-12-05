//! The water cycle of tier 2 at one cell: precipitation, clouds,
//! evaporation, the soil bucket, and the vegetation. Each function works on
//! the values of one cell, so the GPU step can use the same equations.
//! `docs/isotherm/SCIENCE.md` gives the equations and their sources under
//! "Tier 2: circulation and water".

use crate::model::Params;

/// The seconds of a day.
pub const DAY_S: f64 = 86_400.0;

/// The water of each cell that a step changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaterState {
    /// The specific humidity of the air, in kg/kg.
    pub humidity: Vec<f64>,
    /// The water in the soil bucket of each land cell, in kg/m². A sea cell
    /// has 0.
    pub soil: Vec<f64>,
    /// The leaf area index of each land cell, which follows the season.
    pub lai: Vec<f64>,
    /// The canopy of each land cell: the leaf area index of the plants
    /// over a year, which hides the snow.
    pub canopy: Vec<f64>,
}

impl WaterState {
    /// True if each grid has `cells` values.
    pub fn fits(&self, cells: usize) -> bool {
        [&self.humidity, &self.soil, &self.lai, &self.canopy]
            .iter()
            .all(|v| v.len() == cells)
    }

    pub fn is_healthy(&self) -> bool {
        [&self.humidity, &self.soil, &self.lai, &self.canopy]
            .iter()
            .all(|v| v.iter().all(|x| x.is_finite() && *x >= 0.0))
    }

    pub fn heap_bytes(&self) -> u64 {
        ((self.humidity.capacity()
            + self.soil.capacity()
            + self.lai.capacity()
            + self.canopy.capacity())
            * 8) as u64
    }
}

/// The wetness `β` of the soil with the water `soil`, in kg/m², after
/// Manabe (1969).
pub fn wetness(p: &Params, soil: f64) -> f64 {
    (soil / (p.wet_share * p.field_capacity_kg)).clamp(0.0, 1.0)
}

/// The precipitation of a cell, in kg/(m² s): the water above the share
/// `rain_humidity` of the saturation humidity `qs`, which falls in the time
/// scale of rain, and the upslope source of Smith and Barstad (2004).
/// `upslope` is `u·∇z_s`, in m/s, `column` is `ρ_a H_q`, in kg/m², and
/// `density` is `ρ_a`, in kg/m³. The rain of a step takes at most the water
/// of the column.
/// Experiment: the half-width `w` of a uniform spread of the humidity of a
/// cell about its mean `q`, from `ISOTHERM_RAIN_SPREAD` (0 without it).
fn rain_spread() -> f64 {
    static W: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *W.get_or_init(|| {
        std::env::var("ISOTHERM_RAIN_SPREAD")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0)
    })
}

/// The mean of `max(q' - c, 0)` over a uniform spread of `q'` in
/// `[q (1 - w), q (1 + w)]`.
pub fn excess(q: f64, c: f64, w: f64) -> f64 {
    let (a, b) = (q * (1.0 - w), q * (1.0 + w));
    if w <= 0.0 || q <= 0.0 {
        (q - c).max(0.0)
    } else if c >= b {
        0.0
    } else if c <= a {
        q - c
    } else {
        (b - c).powi(2) / (2.0 * (b - a))
    }
}

pub fn precipitation(
    p: &Params,
    q: f64,
    qs: f64,
    upslope: f64,
    column: f64,
    density: f64,
    dt: f64,
) -> f64 {
    let fall = 1.0 - (-dt / p.rain_time_s).exp();
    let saturated = excess(q, p.rain_humidity * qs, rain_spread()) * fall * column / dt;
    let orographic = (p.orographic * density * q * upslope).max(0.0);
    (saturated + orographic).min(q.max(0.0) * column / dt)
}

/// The cloud cover of a cell after Slingo (1987): the larger of the cloud
/// of the relative humidity `rh` and the cloud of convection from the
/// precipitation `precip`, in kg/(m² s). `w` is the vertical speed of the
/// air at the top of the boundary layer, in m/s.
pub fn cloud_cover(p: &Params, rh: f64, w: f64, precip: f64) -> f64 {
    let critical = p.cloud_humidity - p.cloud_humidity_shift * (w / p.cloud_speed).tanh();
    let humid = ((rh - critical) / (1.0 - critical)).clamp(0.0, 1.0);
    let mm = precip * DAY_S;
    let convective = if mm > 0.0 {
        (p.convective_cloud[0] + p.convective_cloud[1] * mm.ln()).clamp(0.0, p.max_convective_cloud)
    } else {
        0.0
    };
    (humid * humid).max(convective)
}

/// `a` of the evaporation `E = ρ_a H_q a (q_s − q)`, in 1/s: the bulk
/// formula `E = ρ_a C_E |U| β (q_s − q)` over the column `ρ_a H_q`. `wind`
/// is the speed of the surface wind, in m/s, and `factor` is the
/// evaporation factor of the humidity setting.
pub fn evaporation_rate(p: &Params, wind: f64, wetness: f64, factor: f64) -> f64 {
    let speed = (wind * wind + p.gust_m_s * p.gust_m_s).sqrt();
    p.exchange * factor * speed * wetness / p.humidity_depth_m
}

/// `a` of the evaporation of the ground of a land cell, in 1/s: the latent
/// heat flux of the ground in the energy balance, `E = (k_g / c_p) w_g β
/// (q_s(T_g) − q)`, with the humidity `q` of the air, over the column
/// `column`, in kg/m². `factor` is the evaporation factor of the humidity
/// setting.
pub fn ground_evaporation_rate(p: &Params, wetness: f64, factor: f64, column: f64) -> f64 {
    p.ground_exchange / p.cp * p.ground_wetness * wetness * factor / column
}

/// The humidity of a column after a step, with the evaporation implicit:
/// `q' = (q + Δt a q_s − Δt P / C) / (1 + Δt a)`, with `C = ρ_a H_q` the
/// column. Returns `q'` and the evaporation `E`, in kg/(m² s), which is
/// negative for dew.
pub fn column_step(q: f64, qs: f64, a: f64, precip: f64, column: f64, dt: f64) -> (f64, f64) {
    let next = ((q + dt * a * qs - dt * precip / column) / (1.0 + dt * a)).max(0.0);
    (next, column * (next - q) / dt + precip)
}

/// The soil bucket after a step: `W' = W + water − evaporation`, both in
/// kg/m² over the step. The water over the field capacity runs off.
/// Returns `W'` and the runoff, in kg/m².
pub fn bucket(p: &Params, soil: f64, water: f64, evaporation: f64) -> (f64, f64) {
    let w = (soil + water - evaporation).max(0.0);
    let runoff = (w - p.field_capacity_kg).max(0.0);
    (w - runoff, runoff)
}

/// The share of the growing season of the temperature `t`, in K: a ramp
/// from 0 to 1 between the two temperatures of the growing season index of
/// Jolly, Nemani, and Running (2005).
pub fn growing_share(p: &Params, t: f64) -> f64 {
    let [cold, warm] = p.growing_k;
    ((t - cold) / (warm - cold)).clamp(0.0, 1.0)
}

/// The leaf area index that the plants of a cell grow toward at the
/// temperature `t`, in K, and the wetness `β` of its soil.
pub fn target_lai(p: &Params, t: f64, wetness: f64) -> f64 {
    p.lai_max * growing_share(p, t) * wetness
}

/// `x` after a step of `dt` seconds of an exponential relaxation toward
/// `target` with the time scale `tau`, in seconds.
pub fn relax(x: f64, target: f64, dt: f64, tau: f64) -> f64 {
    x + (target - x) * (1.0 - (-dt / tau).exp())
}

/// The share of the ground under leaves, from the leaf area index, after
/// Monsi and Saeki (1953).
pub fn vegetation_cover(p: &Params, lai: f64) -> f64 {
    1.0 - (-p.light_extinction * lai).exp()
}

/// The albedo of the snow under the canopy `canopy`, in the visible band
/// and in the infrared band: `SVF α_snow + (1 − SVF) α_can`, with the sky
/// view factor `SVF = exp(−canopy)`, after Räisänen et al. (2014).
pub fn snow_under_canopy(p: &Params, canopy: f64) -> [f64; 2] {
    let svf = (-canopy.max(0.0)).exp();
    std::array::from_fn(|b| svf * p.albedo_snow[b] + (1.0 - svf) * p.albedo_canopy[b])
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = DAY_S;

    #[test]
    fn the_bucket_runs_off_above_its_capacity() {
        let p = Params::earth();
        let (w, r) = bucket(&p, 100.0, 80.0, 5.0);
        assert!((w - p.field_capacity_kg).abs() < 1e-12);
        assert!((r - 25.0).abs() < 1e-12);
        let (w, r) = bucket(&p, 10.0, 2.0, 30.0);
        assert_eq!((w, r), (0.0, 0.0));
    }

    #[test]
    fn the_column_step_closes_its_water() {
        let p = Params::earth();
        let column = 1.2 * p.humidity_depth_m;
        let a = evaporation_rate(&p, 7.0, 1.0, 1.0);
        let (q, e) = column_step(0.01, 0.02, a, 3e-5, column, DT);
        assert!(q > 0.0 && e > 0.0);
        assert!((column * (q - 0.01) - DT * (e - 3e-5)).abs() < 1e-9);
        // Saturated air over a dry surface gives no evaporation.
        let (q, e) = column_step(0.01, 0.02, 0.0, 0.0, column, DT);
        assert_eq!((q, e), (0.01, 0.0));
    }

    #[test]
    fn rain_takes_the_water_above_the_threshold_and_at_most_the_column() {
        let p = Params::earth();
        let column = 2400.0;
        assert_eq!(precipitation(&p, 0.005, 0.01, 0.0, column, 1.2, DT), 0.0);
        let wet = precipitation(&p, 0.012, 0.01, 0.0, column, 1.2, DT);
        assert!(wet > 0.0);
        let steep = precipitation(&p, 0.012, 0.01, 10.0, column, 1.2, DT);
        assert!(steep > wet);
        assert!((steep - 0.012 * column / DT).abs() < 1e-12);
        let lee = precipitation(&p, 0.012, 0.01, -0.5, column, 1.2, DT);
        assert_eq!(lee, wet);
    }

    #[test]
    fn rising_humid_air_has_more_cloud() {
        let p = Params::earth();
        let sinking = cloud_cover(&p, 0.85, -0.02, 0.0);
        let still = cloud_cover(&p, 0.85, 0.0, 0.0);
        let rising = cloud_cover(&p, 0.85, 0.02, 0.0);
        assert!(
            sinking < still && still < rising,
            "{sinking} {still} {rising}"
        );
        assert_eq!(cloud_cover(&p, 0.2, 0.0, 0.0), 0.0);
        assert_eq!(cloud_cover(&p, 1.0, 0.0, 0.0), 1.0);
        let storm = cloud_cover(&p, 0.2, 0.0, 20.0 / DAY_S);
        assert!(storm > 0.5 && storm <= p.max_convective_cloud);
    }

    #[test]
    fn the_canopy_hides_the_snow() {
        let p = Params::earth();
        assert_eq!(snow_under_canopy(&p, 0.0), p.albedo_snow);
        let forest = snow_under_canopy(&p, 3.0);
        assert!(forest[0] < 0.2 && forest[1] < 0.3, "{forest:?}");
    }

    #[test]
    fn the_leaves_follow_the_soil_water_and_the_temperature() {
        let p = Params::earth();
        assert_eq!(target_lai(&p, 250.0, 1.0), 0.0);
        assert_eq!(target_lai(&p, 300.0, 0.0), 0.0);
        assert_eq!(target_lai(&p, 300.0, 1.0), p.lai_max);
        let x = relax(0.0, 6.0, p.lai_time_s, p.lai_time_s);
        assert!((x - 6.0 * (1.0 - (-1.0f64).exp())).abs() < 1e-12);
        assert!(vegetation_cover(&p, 6.0) > 0.9);
    }
}
