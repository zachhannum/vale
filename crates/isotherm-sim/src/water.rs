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
    /// The rain of the last step, in kg/m²/s, which sets the temperature
    /// of the rain of the next step. A run saved with no rain has none.
    pub rain: Vec<f64>,
}

impl WaterState {
    /// True if each grid has `cells` values.
    pub fn fits(&self, cells: usize) -> bool {
        [&self.humidity, &self.soil, &self.lai, &self.canopy]
            .iter()
            .all(|v| v.len() == cells)
            && (self.rain.is_empty() || self.rain.len() == cells)
    }

    pub fn is_healthy(&self) -> bool {
        self.unhealthy().is_none()
    }

    /// The reason of the first value that is not finite or is below 0.
    pub fn unhealthy(&self) -> Option<&'static str> {
        [
            (&self.humidity, "The humidity went out of range."),
            (&self.soil, "The water of the soil went out of range."),
            (&self.lai, "The leaf area went out of range."),
            (&self.canopy, "The water on the leaves went out of range."),
            (&self.rain, "The rain went out of range."),
        ]
        .into_iter()
        .find(|(v, _)| !v.iter().all(|x| x.is_finite() && *x >= 0.0))
        .map(|(_, why)| why)
    }

    pub fn heap_bytes(&self) -> u64 {
        ((self.humidity.capacity()
            + self.soil.capacity()
            + self.lai.capacity()
            + self.canopy.capacity()
            + self.rain.capacity())
            * 8) as u64
    }
}

/// The wetness `β` of the soil with the water `soil`, in kg/m², after
/// Manabe (1969).
pub fn wetness(p: &Params, soil: f64) -> f64 {
    (soil / (p.wet_share * p.field_capacity_kg)).clamp(0.0, 1.0)
}

/// The mean of `max(q' - c, 0)` over a triangular spread of the humidity
/// `q'` about its mean `q`, with the half-width `b`, after Smith (1990).
pub fn excess(q: f64, c: f64, b: f64) -> f64 {
    let x = q - c;
    if b <= 0.0 || x >= b {
        x.max(0.0)
    } else if x <= -b {
        0.0
    } else if x <= 0.0 {
        b * (1.0 + x / b).powi(3) / 6.0
    } else {
        b * (x / b + (1.0 - x / b).powi(3) / 6.0)
    }
}

/// The precipitation of a cell, in kg/(m² s), after Willeit et al. (2022),
/// Eq. A44: the water that enters the column, `supply` = `C + E` in
/// kg/(m² s), falls in the share `r / r_max` of the relative humidity
/// `r = q / q_s`, and over land the water of the column falls at the rate
/// `drizzle_rate r`. The water above the share `rain_humidity` of `qs`,
/// with the spread of the humidity inside the cell after Smith (1990),
/// falls in the time scale of rain. `column` is `ρ_a H_q`, in kg/m². The
/// rain of a step takes at most the water of the column.
#[allow(clippy::too_many_arguments)]
pub fn precipitation(
    p: &Params,
    q: f64,
    qs: f64,
    qs_top: f64,
    supply: f64,
    land: bool,
    column: f64,
    dt: f64,
) -> f64 {
    let r = (q / qs_top).max(0.0);
    let share = (r / p.rain_max_humidity).min(1.0);
    let converged = supply.max(0.0) * share;
    let drizzle = if land {
        p.drizzle_rate * (q / qs).clamp(0.0, 1.0) * q.max(0.0) * column
    } else {
        0.0
    };
    let fall = 1.0 - (-dt / p.rain_time_s).exp();
    let saturated = excess(q, p.rain_humidity * qs, p.rain_spread * qs) * fall * column / dt;
    (converged + drizzle + saturated).min(q.max(0.0) * column / dt)
}

/// The humidity at the height `z`, in m, of the humidity `q` of sea
/// level: `q e^(−z / H)`, with the scale height `H` of the specific
/// humidity, in m.
pub fn humidity_at_height(q: f64, z: f64, scale: f64) -> f64 {
    q * (-z.max(0.0) / scale).exp()
}

/// The saturation humidity of air that the slope lifts in the time of the
/// rain: `q_s e^(−w τ / H_s)`, with the upslope wind `w = u·∇z_s`, in
/// m/s, `τ` = `orographic` × `rain_time_s`, and the scale height of the
/// saturation humidity `H_s = q_s / (Γ dq_s/dT)`. `dqs` is `dq_s/dT`, in
/// 1/K, and `lapse` is `Γ`, in K/m. Sinking air on a lee slope warms, so
/// its `q_s` rises by the same formula.
pub fn lifted_saturation(p: &Params, qs: f64, dqs: f64, upslope: f64, lapse: f64) -> f64 {
    if dqs <= 0.0 {
        return qs;
    }
    let scale = qs / (lapse * dqs);
    qs * (-upslope * p.orographic * p.rain_time_s / scale).exp()
}

/// The cloud cover of a cell after Slingo (1987): the larger of the cloud
/// of the relative humidity `rh` and the cloud of convection from the
/// precipitation `precip`, in kg/(m² s). `w` is the vertical speed of the
/// air at the top of the boundary layer, in m/s.
pub fn cloud_cover(p: &Params, rh: f64, w: f64, precip: f64) -> f64 {
    let critical = p.cloud_humidity - p.cloud_humidity_shift * (w / p.cloud_speed).tanh();
    let humid = ((rh - critical) / (1.0 - critical)).clamp(0.0, 1.0);
    (humid * humid).max(convective_cloud(p, precip))
}

/// The convective cloud of Slingo (1987) of the precipitation `precip`, in
/// kg/(m² s).
pub fn convective_cloud(p: &Params, precip: f64) -> f64 {
    let mm = precip * DAY_S;
    if mm > 0.0 {
        (p.convective_cloud[0] + p.convective_cloud[1] * mm.ln()).clamp(0.0, p.max_convective_cloud)
    } else {
        0.0
    }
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
/// `column`, in kg/m². `ground_wetness` is `w_g` of
/// [`ground_wetness`], and `factor` is the evaporation factor of the
/// humidity setting.
pub fn ground_evaporation_rate(
    p: &Params,
    ground_wetness: f64,
    wetness: f64,
    factor: f64,
    column: f64,
) -> f64 {
    p.ground_exchange / p.cp * ground_wetness * wetness * factor / column
}

/// The share `w_g = r_a / (r_a + r_s)` of the evaporation of a wet surface
/// with no resistance that the ground gives, with the resistance of the
/// air `r_a = ρ_a c_p / k_g` and the surface resistance `r_s` of
/// vegetation with wet soil, in s/m (Allen et al. 1998). `density` is
/// `ρ_a`, in kg/m³.
pub fn ground_wetness(p: &Params, density: f64) -> f64 {
    let air = density * p.cp / p.ground_exchange;
    air / (air + p.surface_resistance_s_m)
}

/// The bound on the evaporation of the open sea, in kg/(m² s): the
/// equilibrium evaporation of Priestley and Taylor (1972), `α ε / (1 + ε)
/// A / L_v`, with `ε = (L_v / c_p) dq_s/dT`, and at most `A / L_v`. `dqs` is
/// `dq_s/dT` at the temperature of the water, in 1/K, and `available` is the
/// energy `A` that the surface has for the evaporation, in W/m². No energy,
/// no evaporation. An infinite factor has no bound.
pub fn equilibrium_evaporation(p: &Params, dqs: f64, available: f64) -> f64 {
    if p.priestley_taylor.is_infinite() {
        return f64::INFINITY;
    }
    let e = p.lv / p.cp * dqs;
    (p.priestley_taylor * e / (1.0 + e)).min(1.0) * available.max(0.0) / p.lv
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
    fn the_equilibrium_evaporation_needs_energy_and_stays_below_its_factor() {
        let p = Params::earth();
        let dqs = |t: f64| crate::model::saturation(t, 101_325.0).1;
        assert_eq!(equilibrium_evaporation(&p, dqs(300.0), 0.0), 0.0);
        assert_eq!(equilibrium_evaporation(&p, dqs(300.0), -50.0), 0.0);
        let warm = equilibrium_evaporation(&p, dqs(300.0), 100.0);
        let cold = equilibrium_evaporation(&p, dqs(275.0), 100.0);
        // A warm surface gives a larger share of its energy to evaporation,
        // and the share is below `α`.
        assert!(cold < warm, "{cold} {warm}");
        assert!(warm * p.lv < p.priestley_taylor * 100.0, "{warm}");
        // At 25 °C, `ε / (1 + ε)` is about 0.74 (Priestley and Taylor 1972).
        let share = equilibrium_evaporation(&p, dqs(298.15), 100.0) * p.lv / 100.0;
        assert!((share / p.priestley_taylor - 0.74).abs() < 0.03, "{share}");
        // A hot surface gives at most all of its energy to evaporation.
        let hot = equilibrium_evaporation(&p, dqs(310.0), 100.0) * p.lv;
        assert!((hot - 100.0).abs() < 1e-9, "{hot}");
    }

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
        // Below the onset of the spread, no rain falls.
        let dry = 0.9 * (p.rain_humidity - p.rain_spread) * 0.01;
        assert_eq!(
            precipitation(&p, dry, 0.01, 0.01, 0.0, false, column, DT),
            0.0
        );
        let wet = precipitation(&p, 0.012, 0.01, 0.01, 0.0, false, column, DT);
        assert!(wet > 0.0);
        assert!(wet <= 0.012 * column / DT);
    }

    #[test]
    fn a_slope_rains_only_from_humid_air() {
        let p = Params::earth();
        let column = 2400.0;
        let (qs, dqs) = (0.01, 6.5e-4);
        let lapse = 6.5e-3;
        // `H_s` is near the 2.4 km of the Clausius–Clapeyron relation.
        let scale = qs / (lapse * dqs);
        assert!((2000.0..3000.0).contains(&scale), "{scale}");
        // Rising air lowers the saturation, and sinking air raises it by
        // the same factor.
        let lifted = lifted_saturation(&p, qs, dqs, 0.03, lapse);
        let sunk = lifted_saturation(&p, qs, dqs, -0.03, lapse);
        assert!(lifted < qs && sunk > qs);
        assert!((lifted * sunk / (qs * qs) - 1.0).abs() < 1e-12);
        assert_eq!(lifted_saturation(&p, qs, dqs, 0.0, lapse), qs);
        // Humid air rains more on the slope than on flat ground.
        let q = 0.007;
        let flat = precipitation(&p, q, qs, qs, 0.0, false, column, DT);
        let slope = precipitation(&p, q, lifted, lifted, 0.0, false, column, DT);
        assert!(slope > flat, "{slope} {flat}");
        // Dry air gives no rain on the same slope.
        let dry = 0.3 * qs;
        assert_eq!(
            precipitation(&p, dry, lifted, lifted, 0.0, false, column, DT),
            0.0
        );
    }

    #[test]
    fn the_humidity_falls_with_height() {
        assert_eq!(humidity_at_height(0.01, 0.0, 4000.0), 0.01);
        assert_eq!(humidity_at_height(0.01, -50.0, 4000.0), 0.01);
        let high = humidity_at_height(0.01, 4000.0, 4000.0);
        assert!((high - 0.01 / std::f64::consts::E).abs() < 1e-12);
    }

    #[test]
    fn the_ground_takes_the_surface_resistance_of_wet_vegetation() {
        let p = Params::earth();
        let w = ground_wetness(&p, 1.225);
        // `r_a` = 1.225 · 1004 / 13.7 ≈ 90 s/m, and `r_s` = 70 s/m.
        let air = 1.225 * p.cp / p.ground_exchange;
        assert!((w - air / (air + 70.0)).abs() < 1e-12);
        assert!((0.5..0.6).contains(&w), "{w}");
    }

    #[test]
    fn the_spread_of_the_humidity_rains_below_the_mean_threshold() {
        let (c, b) = (0.008, 0.003);
        // The mean over the triangular spread, by the midpoint rule.
        let mean = |q: f64| {
            let n = 20_000;
            (0..n)
                .map(|k| {
                    let s = -b + 2.0 * b * (k as f64 + 0.5) / n as f64;
                    (b - s.abs()) / (b * b) * (q + s - c).max(0.0) * 2.0 * b / n as f64
                })
                .sum::<f64>()
        };
        for q in [0.004, 0.0052, 0.0065, 0.008, 0.009, 0.0108, 0.012] {
            let e = excess(q, c, b);
            assert!((e - mean(q)).abs() < 1e-9, "{q}: {e} {}", mean(q));
        }
        // Rain starts at `c - b`, and the spread adds to the mean excess.
        assert_eq!(excess(c - b, c, b), 0.0);
        assert!(excess(c - 0.5 * b, c, b) > 0.0);
        assert!(excess(c, c, b) > 0.0);
        assert_eq!(excess(0.012, c, b), 0.012 - c);
        // Without a spread it is the excess of the mean.
        assert_eq!(excess(0.007, c, 0.0), 0.0);
        assert_eq!(excess(0.009, c, 0.0), 0.009 - c);
        // A dry cell rains under the spread, where the mean is below the
        // threshold.
        let p = Params::earth();
        let qs = 0.01;
        let q = (p.rain_humidity - 0.5 * p.rain_spread) * qs;
        assert!(precipitation(&p, q, qs, qs, 0.0, false, 2400.0, DT) > 0.0);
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
