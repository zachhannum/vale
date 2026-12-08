//! The water of each month: a steady budget of the column water `W`,
//! `E − P(W) − ∇·(u W) + ∇·(K ∇W) = 0`, solved with Newton steps. The rain
//! grows as an exponential of the column relative humidity (Bretherton et
//! al. 2004). The sea evaporates by the bulk formula, and land by the
//! formula of Priestley and Taylor (1972), limited by the water of the soil
//! (Manabe 1969). The eddies mix the water with the diffusivity of the
//! growth rate of Eady (1949).

use super::{Planet, Tune, air};
use crate::grid::{add, dot, scale};
use crate::model::{erfc, saturation};
use crate::sparse_lu::SparseLu;

pub const LATENT: f64 = 2.5e6;
const SIGMA: f64 = 5.670_374e-8;
const DAY: f64 = 86_400.0;

/// The inputs of the water of one month.
pub struct MonthInput<'a> {
    /// The air temperature at the height of each cell, in K.
    pub t_air: &'a [f64],
    /// The temperature of the column at the height of each cell, in K.
    pub t_column: &'a [f64],
    /// The sea surface temperature, in K, and the share of ice of each sea
    /// cell.
    pub sst: &'a [f64],
    pub ice: &'a [f64],
    /// The air of the energy balance at sea level, in K. The sea gives its
    /// heat and its vapour to this air.
    pub t_exchange: &'a [f64],
    pub east: &'a [f64],
    pub north: &'a [f64],
    pub cross_east: &'a [f64],
    pub cross_north: &'a [f64],
    pub shallow_east: &'a [f64],
    pub shallow_north: &'a [f64],
    /// The light absorbed at the top of the air, in W/m².
    pub absorbed: &'a [f64],
    /// The pressure anomaly from the zonal mean, in hPa.
    pub high: &'a [f64],
    /// The Eady growth rate, in 1/s.
    pub growth: &'a [f64],
    /// The zonal-mean temperature of the free troposphere, in K.
    pub free_t: &'a [f64],
    /// The days of the month.
    pub days: f64,
    /// Observed rain for the store of the land, in mm/day (a check).
    pub soil_rain: Option<&'a [f64]>,
    /// The water that the root zone of each cell holds, in mm.
    pub capacity: &'a [f64],
    /// The heat that goes into the ground of land, in W/m².
    pub ground_heat: &'a [f64],
}

/// The water of one month.
pub struct MonthWater {
    /// The rain and the snow, in mm/day.
    pub precipitation: Vec<f64>,
    pub snowfall: Vec<f64>,
    pub evaporation: Vec<f64>,
    /// The potential evaporation of land, in mm/day.
    pub potential: Vec<f64>,
    /// The warming of dry ground, in K.
    pub warming: Vec<f64>,
    /// The share of the energy of land that does not evaporate, 1 − E/E_p.
    pub dryness: Vec<f64>,
    /// The column water, in kg/m².
    pub column: Vec<f64>,
    /// The specific humidity of the air at the surface, in kg/kg.
    pub surface_humidity: Vec<f64>,
    /// The share of the month that the mixed layer of land stays below its
    /// condensation level, as a dry convective layer.
    pub cloudless: Vec<f64>,
    pub saturation: Vec<f64>,
    /// The rain and snow, in kg/(m² s), the unknown of the solve.
    pub rain: Vec<f64>,
    pub spread: Vec<f64>,
    /// Whether the solve of the month met its tolerance.
    pub settled: bool,
    /// The northward flux of the water by the mean wind, in kg/(m s) (a check).
    pub north_flux: Vec<f64>,
    /// The eastward flux of the water by the mean wind, in kg/(m s) (a check).
    pub east_flux: Vec<f64>,
}

/// The water of the land that carries from month to month.
#[derive(Clone)]
pub struct Store {
    pub soil: Vec<f64>,
    pub snow: Vec<f64>,
    pub runoff: Vec<f64>,
}

/// The operator of the transport, with one row for each cell.
struct Transport {
    /// The columns and values of each row, in 1/s.
    rows: Vec<Vec<(u32, f64)>>,
}

/// The latent heat of fusion of ice, in J/kg.
const FUSION: f64 = 3.34e5;

fn transport(
    p: &Planet,
    tune: &Tune,
    input: &MonthInput,
    k: &[f64],
    lcl: &[f64],
    carry: &[f64],
) -> Transport {
    let s = &p.setup;
    let r = s.radius_m;
    let cells = p.len();
    let factor = tune.moisture_wind / tune.surface_wind;
    let mut eddy = eddy_velocity(p, tune, input.free_t, k);
    if std::env::var("DIAG_NOEV").is_ok() {
        eddy.iter_mut().for_each(|v| *v = 0.0);
    }
    let wind: Vec<_> = (0..cells)
        .map(|i| {
            let c = carry[i];
            let keep = c - 1.0;
            let e = input.east[i] + keep * input.cross_east[i] - c * input.shallow_east[i];
            let n = input.north[i] + keep * input.cross_north[i] - c * input.shallow_north[i];
            add(
                scale(add(scale(p.east[i], e), scale(p.north[i], n)), factor),
                scale(p.north[i], eddy[i]),
            )
        })
        .collect();
    let block = std::env::var("DIAG_NOBLOCK").is_err();
    // Stable air below the dividing streamline cannot climb the step to
    // the higher cell, and flows around it: only the air above `Δh − U/N`
    // crosses (Sheppard 1956; Smith 1979). The water of that air is the
    // share `exp(−z/H)` of the column. Above its lifting condensation
    // level, saturated air rises with little stability (Durran and Klemp
    // 1982), so only the dry part of the climb resists.
    let pass_of = |from: usize, to: usize, normal: f64| -> f64 {
        let climb = (s.height_m[to] - s.height_m[from]).min(lcl[from]);
        let lift = climb - normal.abs() / tune.buoyancy;
        if block && lift > 0.0 {
            (-lift / humidity_depth(p, tune)).exp()
        } else {
            1.0
        }
    };
    let normal_of = |i: usize, j: usize, n: [f64; 3]| dot(scale(add(wind[i], wind[j]), 0.5), n);
    let mut rows = Vec::with_capacity(cells);
    for i in 0..cells {
        let area = p.grid.area(i);
        let mut row = vec![(i as u32, 0.0)];
        for e in p.grid.edges(i) {
            let j = e.neighbor as usize;
            let normal = normal_of(i, j, e.normal);
            let (from, to) = if normal > 0.0 { (i, j) } else { (j, i) };
            let pass = pass_of(from, to, normal);
            let flux = normal * pass * e.length / (area * r);
            // The eddies mix the humidity `W / m` of the layers that the two
            // columns share, of mass `min(m_i, m_j)`.
            let (mi, mj) = (s.air_mass[i], s.air_mass[j]);
            let ke = 0.5 * (k[i] + k[j]) * e.length / (e.distance * area * r * r) * mi.min(mj);
            // −∇·(u W) with the upwind value, and the eddy mixing.
            let (to_i, to_j) = if flux > 0.0 {
                (-flux, 0.0)
            } else {
                (0.0, -flux)
            };
            // Each column holds the share `exp(−Δz/H)` of its water above
            // the surface of the higher one.
            let (si, sj) = if block {
                let top = s.height_m[i].max(s.height_m[j]);
                let h = humidity_depth(p, tune);
                let m = mi.min(mj);
                (
                    (-(top - s.height_m[i]) / h).exp() / m,
                    (-(top - s.height_m[j]) / h).exp() / m,
                )
            } else {
                (1.0 / mi, 1.0 / mj)
            };
            row[0].1 += to_i - ke * si;
            row.push((j as u32, to_j + ke * sj));
        }
        rows.push(row);
    }
    Transport { rows }
}

/// The share of the column water that the wind across the isobars
/// carries. That wind fills the friction layer of depth `h` (Holton and
/// Hakim 2013, section 8.4), and the air that converges rises in deep
/// convection and leaves at the top, dry. The friction layer holds the
/// share `1 − exp(−h/H)` of the water of a column with the humidity scale
/// height `H`.
fn cross_carry(p: &Planet, tune: &Tune) -> f64 {
    1.0 - (-tune.layer_m / humidity_depth(p, tune)).exp()
}

/// The share of the column water that the wind across the isobars carries
/// in each cell. That wind fills the Ekman layer of depth `π √(2K/|f|)`
/// (Holton and Hakim 2013, section 8.4.2), which deepens toward the
/// equator. The layer ends at the trade inversion, whose base rises to
/// about 2000 m at the equatorial side of the trades (AMS Glossary, "trade
/// inversion").
fn carry_shares(p: &Planet, tune: &Tune) -> Vec<f64> {
    if tune.ekman_viscosity <= 0.0 {
        return vec![cross_carry(p, tune); p.len()];
    }
    let h = humidity_depth(p, tune);
    (0..p.len())
        .map(|i| {
            let f = (2.0 * p.setup.omega * p.lat[i].sin()).abs().max(1e-12);
            let depth = std::f64::consts::PI * (2.0 * tune.ekman_viscosity / f).sqrt();
            1.0 - (-depth.min(tune.inflow_top_m) / h).exp()
        })
        .collect()
}

/// The humidity scale height, in m: the setting, or else the one of the
/// planet.
fn humidity_depth(p: &Planet, tune: &Tune) -> f64 {
    if tune.humidity_depth_m > 0.0 {
        tune.humidity_depth_m
    } else {
        p.setup.params.humidity_depth_m
    }
}

/// The northward eddy velocity of the column water of each cell, in m/s.
/// The air of a baroclinic eddy moves along half the slope of the
/// isentropes, `s = g |∂T/∂y| / (N² T)` (Green 1970; Vallis 2017,
/// section 9.6). Air that moves poleward rises, so it brings the moister
/// air from below, and the gradient that the eddies mix along their path
/// is `∂q/∂y − (s/2) q / H`, with the humidity scale height `H`. The
/// second part moves the column poleward at `K s / (2 H)`.
pub fn eddy_velocity(p: &Planet, tune: &Tune, zonal_t: &[f64], k: &[f64]) -> Vec<f64> {
    let s = &p.setup;
    let mut grad = vec![[0.0; 3]; p.len()];
    crate::ops::gradient(&p.grid, zonal_t, &mut grad);
    (0..p.len())
        .map(|i| {
            let dtdy = dot(grad[i], p.north[i]) / s.radius_m;
            let slope = s.gravity * dtdy / (tune.buoyancy * tune.buoyancy * zonal_t[i]);
            -k[i] * slope / (2.0 * s.params.humidity_depth_m)
        })
        .collect()
}

/// The mean speed of the surface wind, in m/s, from the wind of the month
/// and the eddy diffusivity `k`. The mean of the squared speed is the
/// square of the mean wind plus the variance of the winds about it. The
/// eddies of the mixing length move at `K / L` in each horizontal
/// direction (Prandtl; Peixoto and Oort 1992, section 11.2), and the gusts
/// of convection add `w_g` (Godfrey and Beljaars 1991).
pub fn surface_speed(tune: &Tune, east: f64, north: f64, k: f64) -> f64 {
    if std::env::var("DIAG_OLDSPEED").is_ok() {
        return east.hypot(north) / tune.surface_wind + tune.gust_m_s;
    }
    let mean = east.hypot(north) / tune.surface_wind;
    let eddy = k / tune.eddy_length_m;
    (mean * mean + 2.0 * eddy * eddy + tune.gust_m_s * tune.gust_m_s).sqrt()
}

/// The eddy diffusivity of each cell, in m²/s, from the meridional
/// gradient of the zonal-mean temperature `zonal_t`, in K.
pub fn diffusivity(p: &Planet, tune: &Tune, zonal_t: &[f64]) -> Vec<f64> {
    growth_rates(p, tune, zonal_t)
        .iter()
        .map(|g| tune.eddy_min + g * tune.eddy_length_m * tune.eddy_length_m)
        .collect()
}

/// The Eady growth rate of each cell, `0.31 g |∂T/∂y| / (N T)`, in 1/s,
/// from the zonal-mean temperature `zonal_t`, in K.
pub fn growth_rates(p: &Planet, tune: &Tune, zonal_t: &[f64]) -> Vec<f64> {
    let s = &p.setup;
    let cells = p.len();
    let mut grad = vec![[0.0; 3]; cells];
    crate::ops::gradient(&p.grid, zonal_t, &mut grad);
    (0..cells)
        .map(|i| {
            let dtdy = dot(grad[i], p.north[i]).abs() / s.radius_m;
            0.31 * s.gravity * dtdy / (tune.buoyancy * zonal_t[i])
        })
        .collect()
}

/// The rain of a cell, relative to the rain at saturation, with the mean
/// column relative humidity `r` and a Gaussian spread `sigma` of it, and
/// the slope in `r`. Below saturation, the rain grows as `exp(a (x − 1))`
/// (Bretherton et al. 2004). Above saturation, the excess rains out on the
/// same time, `1 + a (x − 1)`. The mean over the spread has a closed form.
pub fn storm_rain(a: f64, sigma: f64, r: f64) -> (f64, f64) {
    if sigma < 1e-6 {
        return if r < 1.0 {
            let e = (a * (r - 1.0)).exp();
            (e, a * e)
        } else {
            (1.0 + a * (r - 1.0), a)
        };
    }
    let z = (1.0 - r) / sigma;
    let density = (-0.5 * z * z).exp() / std::f64::consts::TAU.sqrt();
    let above = 0.5 * erfc(z / std::f64::consts::SQRT_2);
    let below = 0.5 * erfc((a * sigma - z) / std::f64::consts::SQRT_2);
    let wet = (a * (r - 1.0) + a * a * sigma * sigma / 2.0).exp() * below;
    let g = wet + above + a * (sigma * density - (1.0 - r) * above);
    (g, a * (wet + above))
}

/// The spread of the column relative humidity at the mean `r`, and its
/// slope in `r`. The variance has the eddy part `(cv r)²` and the part
/// `min(m², c (r_c − r))` below the critical humidity `r_c`. With `c ≤ 1/a`,
/// the rain grows in `r` with a slope of at least `a / 2`.
fn spread_at(cv: f64, (c, m, top): (f64, f64, f64), r: f64) -> (f64, f64) {
    let x = cv * r;
    let d = c * (top - r).max(0.0);
    let (y2, dy2) = if r < top && d < m * m {
        (d, -c)
    } else {
        (d.min(m * m), 0.0)
    };
    let s = (x * x + y2).sqrt();
    if s < 1e-12 {
        return (0.0, 0.0);
    }
    (s, (x * cv + 0.5 * dy2) / s)
}

/// The relative rain and its slope in `r` with the spread of `spread_at`.
/// The mean of `f` over a Gaussian spread grows with the spread as `σ
/// E[f'']`, and `f'' = a² exp(a (x − 1))` below saturation, so `∂g/∂σ = σ
/// a² E[exp(a (x − 1)); x < 1]`.
fn storm_rain_scaled(a: f64, cv: f64, c: (f64, f64, f64), r: f64) -> (f64, f64) {
    let (sigma, dsigma) = spread_at(cv, c, r);
    let (g, dr) = storm_rain(a, sigma, r);
    if sigma < 1e-6 {
        return (g, dr);
    }
    let above = 0.5 * erfc((1.0 - r) / sigma / std::f64::consts::SQRT_2);
    let wet = dr / a - above;
    (g, dr + dsigma * sigma * a * a * wet)
}

/// The mean column relative humidity at the relative rain `g` of
/// `storm_rain`, with the spread of `spread_at`.
fn humidity_of_rain(a: f64, cv: f64, c: (f64, f64, f64), g: f64) -> f64 {
    let mut r = if g < 1.0 {
        1.0 + g.ln() / a
    } else {
        1.0 + (g - 1.0) / a
    };
    // Below saturation the spread raises the rain by `exp(a² σ² / 2)`.
    if g < 1.0 {
        let (sigma, _) = spread_at(cv, c, r);
        r = (r - a * sigma * sigma / 2.0).max(1e-3);
    }
    for _ in 0..40 {
        let (v, d) = storm_rain_scaled(a, cv, c, r);
        let step = (v.ln() - g.ln()) * v / d;
        r = (r - step.clamp(-0.5, 0.5)).max(1e-3);
        if step.abs() < 1e-7 {
            break;
        }
    }
    r
}

/// Solves the water of one month, and updates the store of the land.
pub fn month(
    p: &Planet,
    tune: &Tune,
    input: &MonthInput,
    k: &[f64],
    store: &mut Store,
    start: Option<&[f64]>,
    lu: &mut Option<SparseLu>,
) -> MonthWater {
    let s = &p.setup;
    let cells = p.len();
    let ps = s.atmosphere.surface_pressure_pa;
    let rho = s.air_density;
    let gamma = s.params.cp * ps / (0.622 * LATENT);
    // The saturation column and the evaporation.
    let mut ws = vec![0.0; cells];
    let mut evap = vec![0.0; cells];
    let mut warming = vec![0.0; cells];
    let mut dryness = vec![0.0; cells];
    let mut potential_day = vec![0.0; cells];
    let mut mixed = vec![0.0; cells];
    let mut sea_q = vec![0.0; cells];
    let mut sea_flux = vec![0.0; cells];
    let mut sea_mix = vec![0.0; cells];
    let mut sea_k = vec![0.0; cells];
    // The air subsides where its adiabatic warming meets its radiative
    // cooling, and the subcloud layer entrains at that speed.
    let entrain = air::RADIATIVE_COOLING_K_S / (s.gravity / s.params.cp - s.lapse);
    let above = (-air::SUBCLOUD_M / s.params.humidity_depth_m).exp();
    let ten_m = super::wind::land_ratio(tune);
    for i in 0..cells {
        let t = input.t_air[i];
        let (_, dqs) = saturation(t, ps * s.air_mass[i]);
        let (q_column, _) = saturation(input.t_column[i], ps * s.air_mass[i]);
        ws[i] = s.column_kg * q_column * s.air_mass[i];
        let speed = surface_speed(tune, input.east[i], input.north[i], k[i]);
        if s.land[i] {
            let mut net = tune.surface_share * input.absorbed[i]
                - tune.net_longwave * SIGMA * t.powi(4)
                - input.ground_heat[i];
            // Over snow, the energy first melts the snow: `L_f M`, with the
            // melt `M` of the degree-day law.
            if store.snow[i] > 0.0 {
                let melt = (tune.melt_mm_per_k_day * (t - 273.15).max(0.0))
                    .min(store.snow[i] / input.days)
                    / DAY;
                net -= FUSION * melt;
            }
            let delta = dqs * ps / 0.622;
            let potential = if tune.surface_resistance > 0.0 {
                // Penman-Monteith (Monteith 1965), `λE = (Δ A + ρ c_p D / r_a)
                // / (Δ + γ (1 + r_s / r_a))`, with the deficit `D` of the air
                // that makes a wet surface evaporate at the rate of Priestley
                // and Taylor (1972): `ρ c_p D / r_a = (α − 1) Δ A`. So
                // `λE = α Δ A / (Δ + γ (1 + r_s / r_a))`. The aerodynamic
                // resistance is that of the reference surface, `r_a = 208 /
                // u₂`, with the 2 m wind `u₂ = 0.748 u₁₀` (Allen et al. 1998,
                // FAO-56, equations 4 and 47). The stomata close in the cold
                // and in the heat: the conductance falls by `1 − 0.0016 (298 −
                // T)²` (Jarvis 1976; Noilhan and Planton 1989). Snow has no
                // surface resistance, for the days of the month that the
                // degree-day law leaves snow on the ground.
                let u2 = 0.748 * speed * ten_m;
                let ra = 208.0 / u2.max(0.5);
                let open = 1.0 - 0.0016 * (298.0 - t).powi(2);
                let rs = tune.surface_resistance / open.max(1e-3);
                let rate = tune.melt_mm_per_k_day * (t - 273.15).max(0.0) * input.days;
                let snow_days = if store.snow[i] <= 0.0 {
                    0.0
                } else if rate > 0.0 {
                    (store.snow[i] / rate).min(1.0)
                } else {
                    1.0
                };
                let share = snow_days * delta / (delta + gamma)
                    + (1.0 - snow_days) * delta / (delta + gamma * (1.0 + rs / ra));
                s.params.priestley_taylor * share * net.max(0.0) / LATENT
            } else {
                s.params.priestley_taylor * delta / (delta + gamma) * net.max(0.0) / LATENT
            };
            potential_day[i] = potential * DAY;
            let wet = (store.soil[i] / (0.75 * input.capacity[i])).min(1.0);
            let melt_wet = if store.snow[i] > 0.0 { 1.0 } else { wet };
            evap[i] = potential * melt_wet;
            // The energy that dry ground does not evaporate warms it, until
            // the longwave and the sensible heat carry it. The sensible heat
            // goes through the ground exchange of the energy balance.
            let conductance = 4.0 * SIGMA * t.powi(3) + s.params.ground_exchange;
            warming[i] = tune.dry_warming * LATENT * (potential - evap[i]) / conductance;
            if potential > 0.0 {
                dryness[i] = 1.0 - evap[i] / potential;
            }
            // The convective mixed layer grows into the stable air above it
            // over the day: `h² = 2 (1 + 2A) ∫H dt / (ρ c_p γ_θ)` (Tennekes
            // 1973; Garratt 1992, section 6.1), with the sensible heat `H`
            // of the energy that does not evaporate.
            let sensible = (net - LATENT * evap[i]).max(0.0);
            let stable = (s.gravity / s.params.cp - s.lapse).max(1e-4);
            mixed[i] = (2.0 * (1.0 + 2.0 * air::ENTRAINMENT) * sensible * DAY
                / (rho * s.params.cp * stable))
                .sqrt();
        } else {
            let (q_sea, _) = saturation(input.sst[i], ps);
            let k = s.params.exchange * speed;
            sea_q[i] = q_sea;
            // A layer heated from below grows into the stable air above it
            // at `(1 + 2A) F / (γ h)`, with the buoyancy flux `F` of the
            // surface (Tennekes 1973; Garratt 1992, section 6.1). A layer
            // that does not grow entrains as fast as the air subsides. The
            // latent part of `F` takes the humidity of the steady layer.
            let entrain = if std::env::var("DIAG_NOGROW").is_ok() {
                entrain
            } else {
                let sensible = k * (input.sst[i] - t).max(0.0);
                let latent = 0.61 * t * k * q_sea * entrain / (k + entrain);
                let gamma_theta = s.gravity / s.params.cp - s.lapse;
                let grow = (1.0 + 2.0 * air::ENTRAINMENT) * (sensible + latent)
                    / (gamma_theta * tune.layer_m);
                entrain.max(grow)
            };
            sea_flux[i] =
                rho * k * entrain / (k + entrain) * (1.0 - input.ice[i]) * s.evaporation_factor;
            sea_mix[i] = k / (k + entrain);
            sea_k[i] = k;
        }
    }
    // The subcloud layer over the sea takes the water of the surface and
    // entrains the drier air above it, as fast as that air subsides
    // (Betts and Ridgway 1989; Lilly 1968). The humidity of the air above
    // the layer follows the column water. Over cold dry air from a
    // continent the sea evaporates more.
    let sea_evap = |i: usize, w: f64| -> (f64, f64) {
        let q_free = w / s.column(i) * above;
        let e = sea_flux[i] * (sea_q[i] - q_free);
        if e > 0.0 {
            (e, -sea_flux[i] * above / s.column(i))
        } else {
            (0.0, 0.0)
        }
    };
    // The subcloud air over the sea comes to the balance of its place in
    // the time `τ = h / (k + w_e)`. Over that time the wind and the eddies
    // carry it from upstream, so the air from a cold, dry continent stays
    // dry far over the sea: `u·∇q − ∇·(K ∇q) = (q_eq − q) / τ`, with the
    // air of the land at the coast (Garratt 1992, section 6.2).
    let modify = std::env::var("DIAG_MOD").is_ok();
    let subcloud_lu = modify.then(|| {
        let r = s.radius_m;
        let rows: Vec<Vec<(u32, f64)>> = (0..cells)
            .map(|i| {
                let mut row = vec![(i as u32, 1.0)];
                if s.land[i] {
                    for e in p.grid.edges(i) {
                        row.push((e.neighbor, 0.0));
                    }
                    return row;
                }
                let tau = air::SUBCLOUD_M / (sea_k[i] + entrain);
                let area = p.grid.area(i);
                for e in p.grid.edges(i) {
                    let j = e.neighbor as usize;
                    let u = 0.5
                        * ((input.east[i] + input.east[j]) * dot(p.east[i], e.normal)
                            + (input.north[i] + input.north[j]) * dot(p.north[i], e.normal));
                    let inflow = (-u).max(0.0) * e.length / (area * r);
                    let mix = 0.5 * (k[i] + k[j]) * e.length / (e.distance * area * r * r);
                    let c = tau * (inflow + mix);
                    row[0].1 += c;
                    row.push((j as u32, -c));
                }
                row
            })
            .collect();
        let points: Vec<[f64; 3]> = (0..cells).map(|i| p.grid.center(i)).collect();
        SparseLu::new(rows, points, u64::MAX).expect("subcloud")
    });
    let subcloud = |w: &[f64]| -> Vec<f64> {
        let mut x: Vec<f64> = (0..cells)
            .map(|i| {
                if s.land[i] {
                    w[i] / s.column_kg
                } else {
                    sea_mix[i] * sea_q[i] + (1.0 - sea_mix[i]) * w[i] / s.column(i) * above
                }
            })
            .collect();
        if let Some(lu) = &subcloud_lu {
            let mut work = vec![0.0; cells];
            lu.solve(&mut x, &mut work);
        }
        x
    };
    let mut qm = vec![0.0; cells];
    // The rain at saturation of each cell, in kg/(m² s). Air under a high
    // subsides and rains less.
    let tau = tune.rain_hours * 3600.0;
    let a = tune.rain_steepness;
    let top: Vec<f64> = (0..cells)
        .map(|i| ws[i] / tau * (-tune.subsidence_per_hpa * input.high[i].max(0.0)).exp())
        .collect();
    // The eddies move the air across the gradient of the saturation
    // column by a mixing length, so the column relative humidity spreads
    // by `r L |∂ ln w_s/∂y|` (Prandtl's mixing length; Peixoto and Oort
    // 1992, section 11.2).
    let mut grad = vec![[0.0; 3]; cells];
    crate::ops::gradient(&p.grid, input.free_t, &mut grad);
    let spread: Vec<f64> = (0..cells)
        .map(|i| {
            let dtdy = dot(grad[i], p.north[i]).abs() / s.radius_m;
            let (q, dq) = saturation(input.free_t[i], ps);
            tune.eddy_length_m * dtdy * dq / q
        })
        .collect();
    // Convection over sunlit wet land spreads the humidity more, so land
    // rains at a lower mean column humidity than the sea (Schiro et al.
    // 2016; Bergemann and Jakob 2016). Dry ground gives no such spread.
    let deficit: Vec<(f64, f64, f64)> = (0..cells)
        .map(|i| {
            let c = if s.land[i] {
                let wet = 1.0 - dryness[i];
                tune.deficit_spread + wet * (tune.deficit_spread_land - tune.deficit_spread)
            } else {
                tune.deficit_spread
            };
            (c.min(1.0 / a), tune.spread_max, tune.spread_top)
        })
        .collect();
    // The column water at the rain `pr`, and its derivative.
    let column = |i: usize, pr: f64| -> (f64, f64) {
        let g = pr.max(1e-12) / top[i];
        let c = deficit[i];
        let r = humidity_of_rain(a, spread[i], c, g);
        let (_, slope) = storm_rain_scaled(a, spread[i], c, r);
        (ws[i] * r, ws[i] / (top[i] * slope))
    };
    // The unknown is the rain. Start from the local balance.
    let mut pr: Vec<f64> = match start {
        Some(p0) => p0.to_vec(),
        None => evap.iter().map(|e| e.max(1e-7)).collect(),
    };
    // The lifting condensation level of the air of each cell at the start,
    // `125 m` for each kelvin of the dew-point depression (Lawrence 2005).
    let lcl: Vec<f64> = {
        let w0: Vec<f64> = (0..cells).map(|i| column(i, pr[i]).0).collect();
        let q0 = subcloud(&w0);
        (0..cells)
            .map(|i| {
                let t = input.t_air[i];
                let pa = ps * s.air_mass[i];
                let q = if s.land[i] {
                    (w0[i] / s.column_kg).min(frost_saturation(t, pa))
                } else {
                    q0[i]
                };
                let e = (q * pa / (0.622 + 0.378 * q)).max(1e-3);
                let x = (e / 611.2).ln();
                let dew = 273.15 + 243.5 * x / (17.67 - x);
                if std::env::var("DIAG_NOLCL").is_ok() {
                    f64::INFINITY
                } else {
                    125.0 * (t - dew).max(0.0)
                }
            })
            .collect()
    };
    let carry = carry_shares(p, tune);
    let op = transport(p, tune, input, k, &lcl, &carry);
    let points: Vec<[f64; 3]> = (0..cells).map(|i| p.grid.center(i)).collect();
    let mut last = f64::INFINITY;
    let mut slope = vec![0.0; cells];
    let mut evap_slope = vec![0.0; cells];
    let mut w = vec![0.0; cells];
    let mut settled = false;
    for _ in 0..tune.water_newton {
        // F = E − P + A W(P), and J = −I + A W'(P).
        for i in 0..cells {
            let (wi, d) = column(i, pr[i]);
            w[i] = wi;
            slope[i] = d;
        }
        qm = subcloud(&w);
        for i in 0..cells {
            if !s.land[i] {
                let (_, de) = sea_evap(i, w[i]);
                let flux = rho * sea_k[i] * (1.0 - input.ice[i]) * s.evaporation_factor;
                evap[i] = (flux * (sea_q[i] - qm[i])).max(0.0);
                evap_slope[i] = de * slope[i];
            }
        }
        let mut f = vec![0.0; cells];
        for i in 0..cells {
            let mut aw = 0.0;
            for &(j, v) in &op.rows[i] {
                aw += v * w[j as usize];
            }
            f[i] = -(evap[i] - pr[i] + aw);
        }
        let max_f = f.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        if std::env::var("DIAG_DEBUG").is_ok() {
            eprintln!("newton max residual {:.4} mm/day", max_f * DAY);
            let k = (0..cells)
                .max_by(|&a, &b| f[a].abs().total_cmp(&f[b].abs()))
                .unwrap();
            eprintln!(
                "  cell {k} lat {:.1} land {} pr {:.3e} w {:.2} ws {:.2} e {:.3e} f {:.3e} diag {:.3e}",
                p.lat[k].to_degrees(),
                s.land[k],
                pr[k],
                w[k],
                ws[k],
                evap[k],
                f[k],
                op.rows[k][0].1
            );
        }
        if max_f * DAY < tune.water_tolerance {
            settled = true;
            break;
        }
        if max_f > 0.5 * last {
            *lu = None;
        }
        last = max_f;
        if lu.is_none() {
            let rows: Vec<Vec<(u32, f64)>> = op
                .rows
                .iter()
                .enumerate()
                .map(|(i, row)| {
                    let mut row: Vec<(u32, f64)> = row
                        .iter()
                        .map(|&(j, v)| (j, v * slope[j as usize]))
                        .collect();
                    row[0].1 -= 1.0;
                    debug_assert_eq!(row[0].0 as usize, i);
                    row[0].1 += evap_slope[i];
                    row
                })
                .collect();
            *lu = SparseLu::new(rows, points.clone(), u64::MAX);
        }
        let Some(factor) = lu.as_ref() else { break };
        let apply = |x: &[f64], out: &mut [f64]| {
            for i in 0..cells {
                let mut v = -x[i] + evap_slope[i] * x[i];
                for &(j, a) in &op.rows[i] {
                    v += a * slope[j as usize] * x[j as usize];
                }
                out[i] = v;
            }
        };
        let step = gmres(
            &apply,
            |x: &mut [f64], work: &mut [f64]| factor.solve(x, work),
            &f,
            tune.water_corrections,
            1e-3,
        );
        for i in 0..cells {
            pr[i] = (pr[i] + step[i]).max(0.1 * pr[i]);
        }
    }
    let rain = pr.clone();
    if std::env::var("DIAG_FLUX").is_ok() {
        // Zonal-mean northward flux of each band of 5°, in kg/(m s): mean
        // wind, eddy velocity, eddy mixing; and P, E in mm/day.
        let eddy = eddy_velocity(p, tune, input.free_t, k);
        let factor = tune.moisture_wind / tune.surface_wind;
        let q: Vec<f64> = (0..cells).map(|i| w[i] / s.air_mass[i]).collect();
        let mut gq = vec![[0.0; 3]; cells];
        crate::ops::gradient(&p.grid, &q, &mut gq);
        let mut line = String::from("flux");
        for b in (-14..=14).rev() {
            let c = b as f64 * 5.0;
            let mut sum = [0.0f64; 6];
            for i in 0..cells {
                let la = p.lat[i].to_degrees();
                if (la - c).abs() > 2.5 {
                    continue;
                }
                if let Ok(b) = std::env::var("DIAG_FLUXLON") {
                    let v: Vec<f64> = b.split(',').map(|x| x.parse().unwrap()).collect();
                    let lo = p.grid.lat_lon(i).1.to_degrees();
                    if lo < v[0] || lo > v[1] || !s.land[i] {
                        continue;
                    }
                }
                let a = p.grid.area(i);
                let cm = carry[i];
                let keep = cm - 1.0;
                let n = input.north[i] + keep * input.cross_north[i] - cm * input.shallow_north[i];
                let dqdy = dot(gq[i], p.north[i]) / s.radius_m;
                let v = [
                    n * factor * w[i],
                    eddy[i] * w[i],
                    -k[i] * s.air_mass[i] * dqdy,
                    pr[i] * DAY,
                    evap[i] * DAY,
                    1.0,
                ];
                for (x, y) in sum.iter_mut().zip(v) {
                    *x += y * a;
                }
            }
            let n = sum[5].max(1e-30);
            line += &format!(
                " {c:.0}:{:.1},{:.1},{:.1},{:.2},{:.2}",
                sum[0] / n,
                sum[1] / n,
                sum[2] / n,
                sum[3] / n,
                sum[4] / n
            );
        }
        eprintln!("{line}");
        let mut line = String::from("speed");
        for b in (-14..=14).rev() {
            let c = b as f64 * 5.0;
            let mut sum = [0.0f64; 6];
            for i in 0..cells {
                if s.land[i] || (p.lat[i].to_degrees() - c).abs() > 2.5 {
                    continue;
                }
                let a = p.grid.area(i);
                let sp = surface_speed(tune, input.east[i], input.north[i], k[i]);
                let qs = qm[i];
                sum[0] += sp * a;
                sum[1] += k[i] / tune.eddy_length_m * a;
                sum[2] += a;
                sum[3] += evap[i] * DAY * a;
                sum[4] += 1000.0 * (sea_q[i] - qs) * a;
                sum[5] += (input.sst[i] - 273.15) * a;
            }
            let n = sum[2].max(1e-30);
            line += &format!(
                " {c:.0}:{:.2},{:.2},{:.2},{:.2},{:.2}",
                sum[0] / n,
                sum[1] / n,
                sum[3] / n,
                sum[4] / n,
                sum[5] / n
            );
        }
        eprintln!("{line}");
    }
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(b) = std::env::var("DIAG_BOX") {
        // "call,lat0,lat1,lon0,lon1": the budget of each band of 3° in the box.
        let v: Vec<f64> = b.split(',').map(|x| x.parse().unwrap()).collect();
        if call == v[0] as usize || v[0] < 0.0 {
            let mut lat = v[1];
            while lat < v[2] {
                let mut sum = [0.0f64; 9];
                for i in 0..cells {
                    let (la, lo) = p.grid.lat_lon(i);
                    let (la, lo) = (la.to_degrees(), lo.to_degrees());
                    if (std::env::var("DIAG_SEA").is_err() && !s.land[i])
                        || la < lat
                        || la >= lat + 3.0
                        || lo < v[3]
                        || lo > v[4]
                    {
                        continue;
                    }
                    let (mut adv, mut dif) = (0.0, 0.0);
                    let area = p.grid.area(i);
                    let r = s.radius_m;
                    for e in p.grid.edges(i) {
                        let j = e.neighbor as usize;
                        let (mi, mj) = (s.air_mass[i], s.air_mass[j]);
                        let ke = 0.5 * (k[i] + k[j]) * e.length / (e.distance * area * r * r)
                            * mi.min(mj);
                        dif += ke * (w[j] / mj - w[i] / mi);
                    }
                    for &(j, x) in &op.rows[i] {
                        adv += x * w[j as usize];
                    }
                    adv -= dif;
                    let row = [
                        pr[i] * DAY,
                        evap[i] * DAY,
                        adv * DAY,
                        dif * DAY,
                        w[i] / ws[i],
                        ws[i],
                        input.growth[i] * DAY,
                        input.high[i],
                        1.0,
                    ];
                    for (a, b) in sum.iter_mut().zip(row) {
                        *a += b;
                    }
                }
                let n = sum[8].max(1.0);
                eprintln!(
                    "box {call} {lat:.0}: P {:.2} E {:.2} adv {:.2} dif {:.2} r {:.2} ws {:.1} growth {:.2} high {:.1} n {n}",
                    sum[0] / n,
                    sum[1] / n,
                    sum[2] / n,
                    sum[3] / n,
                    sum[4] / n,
                    sum[5] / n,
                    sum[6] / n,
                    sum[7] / n
                );
                lat += 3.0;
            }
        }
    }
    if std::env::var("DIAG_SPIKES").is_ok() {
        // Rain against the mean of the neighbours, with the terms of the budget.
        let mut list: Vec<(f64, usize)> = (0..cells)
            .map(|i| {
                let nb = p.grid.edges(i);
                let mean =
                    nb.iter().map(|e| pr[e.neighbor as usize]).sum::<f64>() / nb.len() as f64;
                (pr[i] - mean, i)
            })
            .collect();
        list.sort_by(|a, b| b.0.total_cmp(&a.0));
        for &(d, i) in list.iter().take(12) {
            // Advection and diffusion parts of the convergence.
            let (mut adv, mut dif) = (0.0, 0.0);
            let area = p.grid.area(i);
            let r = s.radius_m;
            for e in p.grid.edges(i) {
                let j = e.neighbor as usize;
                let (mi, mj) = (s.air_mass[i], s.air_mass[j]);
                let ke = 0.5 * (k[i] + k[j]) * e.length / (e.distance * area * r * r) * mi.min(mj);
                dif += ke * (w[j] / mj - w[i] / mi);
            }
            for &(j, v) in &op.rows[i] {
                adv += v * w[j as usize];
            }
            adv -= dif;
            let coast = p
                .grid
                .edges(i)
                .iter()
                .any(|e| s.land[e.neighbor as usize] != s.land[i]);
            eprintln!(
                "spike lat {:.0} lon {:.0} land {} coast {} h {:.0} P {:.1} dP {:.1} E {:.1} adv {:.1} dif {:.1} w/ws {:.2} high {:.1} u {:.1},{:.1} x {:.1},{:.1}",
                p.lat[i].to_degrees(),
                p.grid.lat_lon(i).1.to_degrees(),
                s.land[i] as u8,
                coast as u8,
                s.height_m[i],
                pr[i] * DAY,
                d * DAY,
                evap[i] * DAY,
                adv * DAY,
                dif * DAY,
                w[i] / ws[i],
                input.high[i],
                input.east[i],
                input.north[i],
                input.cross_east[i],
                input.cross_north[i],
            );
        }
    }
    if std::env::var("DIAG_CELLS").is_ok() {
        for (name, la, lo) in [
            ("wpac", 32.0f64, 145.0f64),
            ("amazon", -4.0, -60.0),
            ("natl", 45.0, -35.0),
            ("seusa", 32.0, -85.0),
        ] {
            let d = crate::grid::normalize([
                la.to_radians().cos() * lo.to_radians().cos(),
                la.to_radians().cos() * lo.to_radians().sin(),
                la.to_radians().sin(),
            ]);
            let i = p.grid.cell_of(d);
            let mut conv = 0.0;
            for &(j, v) in &op.rows[i] {
                conv += v * column(j as usize, rain[j as usize]).0;
            }
            eprintln!(
                "{name} land {} t {:.1} sst {:.1} u {:.1},{:.1} E {:.2} P {:.2} conv {:.2} W {:.1} ws {:.1} high {:.1} growth {:.2}/day",
                s.land[i],
                input.t_air[i] - 273.15,
                input.sst[i] - 273.15,
                input.east[i],
                input.north[i],
                evap[i] * DAY,
                rain[i] * DAY,
                conv * DAY,
                column(i, rain[i]).0,
                ws[i],
                input.high[i],
                input.growth[i] * DAY
            );
        }
    }
    let mut precipitation = vec![0.0; cells];
    let mut snowfall = vec![0.0; cells];
    for i in 0..cells {
        let pr = rain[i] * DAY;
        precipitation[i] = pr;
        let pr = match input.soil_rain {
            Some(o) if o[i].is_finite() => o[i],
            _ => pr,
        };
        let tc = input.t_air[i] - 273.15;
        let snow = s.params.snow_share(input.t_air[i]);
        snowfall[i] = pr * snow;
        if s.land[i] {
            let e = evap[i] * DAY;
            store.snow[i] += snowfall[i] * input.days;
            let melt = (tune.melt_mm_per_k_day * tc.max(0.0) * input.days).min(store.snow[i]);
            store.snow[i] -= melt;
            let water = store.soil[i] + (pr - snowfall[i] - e) * input.days + melt;
            store.runoff[i] = (water - input.capacity[i]).max(0.0) / input.days;
            store.soil[i] = water.clamp(0.0, input.capacity[i]);
        }
    }
    let final_column: Vec<f64> = (0..cells).map(|i| column(i, rain[i]).0).collect();
    let north_flux: Vec<f64> = (0..cells)
        .map(|i| {
            let c = carry[i];
            let n = input.north[i] + (c - 1.0) * input.cross_north[i] - c * input.shallow_north[i];
            n * tune.moisture_wind / tune.surface_wind * final_column[i]
        })
        .collect();
    let east_flux: Vec<f64> = (0..cells)
        .map(|i| {
            let c = carry[i];
            let e = input.east[i] + (c - 1.0) * input.cross_east[i] - c * input.shallow_east[i];
            e * tune.moisture_wind / tune.surface_wind * final_column[i]
        })
        .collect();
    MonthWater {
        north_flux,
        east_flux,
        precipitation,
        snowfall,
        evaporation: evap.iter().map(|e| e * DAY).collect(),
        potential: potential_day,
        warming,
        dryness,
        column: final_column.clone(),
        surface_humidity: (0..cells)
            .map(|i| {
                let w = final_column[i];
                if s.land[i] {
                    if std::env::var("DIAG_OLDQ").is_ok() {
                        return w / s.column_kg;
                    }
                    // The air holds no more than its saturation, over ice
                    // below freezing (Alduchov and Eskridge 1996).
                    (w / s.column_kg).min(frost_saturation(input.t_air[i], ps * s.air_mass[i]))
                } else {
                    qm[i]
                }
            })
            .collect(),
        cloudless: (0..cells)
            .map(|i| {
                if !s.land[i] {
                    return 0.0;
                }
                // A mixed layer that reaches its condensation level forms
                // clouds and convects (Ek and Holtslag 2004).
                let pa = ps * s.air_mass[i];
                let t = input.t_air[i];
                let q = (final_column[i] / s.column_kg).min(frost_saturation(t, pa));
                let e = (q * pa / (0.622 + 0.378 * q)).max(1e-3);
                let x = (e / 611.2).ln();
                let dew = 273.15 + 243.5 * x / (17.67 - x);
                let lcl = (125.0 * (t - dew)).max(1.0);
                (2.0 - mixed[i] / lcl).clamp(0.0, 1.0)
            })
            .collect(),
        rain,
        saturation: ws,
        spread,
        settled,
    }
}

/// The saturation specific humidity over water, and over ice below
/// freezing (Alduchov and Eskridge 1996), in kg/kg.
fn frost_saturation(t: f64, pressure_pa: f64) -> f64 {
    if t >= 273.15 {
        return saturation(t, pressure_pa).0;
    }
    let es = 611.21 * (22.587 * (t - 273.16) / (t + 0.7)).exp();
    0.622 * es / (pressure_pa - 0.378 * es)
}

/// Solves `J x = b` with restarted GMRES, right-preconditioned by `m`,
/// from `x = 0`, with up to `inner` vectors and one restart.
fn gmres(
    j: &dyn Fn(&[f64], &mut [f64]),
    m: impl Fn(&mut [f64], &mut [f64]),
    b: &[f64],
    inner: usize,
    tolerance: f64,
) -> Vec<f64> {
    let n = b.len();
    let norm = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    let mut x = vec![0.0; n];
    let mut work = vec![0.0; n];
    let b_norm = norm(b).max(1e-30);
    for _ in 0..2 {
        let mut r = b.to_vec();
        let mut jx = vec![0.0; n];
        j(&x, &mut jx);
        for k in 0..n {
            r[k] -= jx[k];
        }
        let beta = norm(&r);
        if beta / b_norm < tolerance {
            break;
        }
        let mut v: Vec<Vec<f64>> = vec![r.iter().map(|x| x / beta).collect()];
        let mut z: Vec<Vec<f64>> = Vec::new();
        let mut h = vec![vec![0.0; inner]; inner + 1];
        let (mut cs, mut sn) = (vec![0.0; inner], vec![0.0; inner]);
        let mut g = vec![0.0; inner + 1];
        g[0] = beta;
        let mut used = 0;
        for k in 0..inner {
            let mut zk = v[k].clone();
            m(&mut zk, &mut work);
            let mut w = vec![0.0; n];
            j(&zk, &mut w);
            z.push(zk);
            for (i, vi) in v.iter().enumerate() {
                let d: f64 = w.iter().zip(vi).map(|(a, b)| a * b).sum();
                h[i][k] = d;
                for (wl, vl) in w.iter_mut().zip(vi) {
                    *wl -= d * vl;
                }
            }
            let wn = norm(&w);
            h[k + 1][k] = wn;
            for i in 0..k {
                let t = cs[i] * h[i][k] + sn[i] * h[i + 1][k];
                h[i + 1][k] = -sn[i] * h[i][k] + cs[i] * h[i + 1][k];
                h[i][k] = t;
            }
            let d = (h[k][k] * h[k][k] + h[k + 1][k] * h[k + 1][k])
                .sqrt()
                .max(1e-300);
            cs[k] = h[k][k] / d;
            sn[k] = h[k + 1][k] / d;
            h[k][k] = d;
            h[k + 1][k] = 0.0;
            g[k + 1] = -sn[k] * g[k];
            g[k] *= cs[k];
            used = k + 1;
            if g[k + 1].abs() / b_norm < tolerance || wn < 1e-300 {
                break;
            }
            v.push(w.iter().map(|x| x / wn).collect());
        }
        let mut y = vec![0.0; used];
        for i in (0..used).rev() {
            let mut t = g[i];
            for k in i + 1..used {
                t -= h[i][k] * y[k];
            }
            y[i] = t / h[i][i];
        }
        for (k, zk) in z.iter().take(used).enumerate() {
            for (xl, zl) in x.iter_mut().zip(zk) {
                *xl += y[k] * zl;
            }
        }
    }
    x
}
