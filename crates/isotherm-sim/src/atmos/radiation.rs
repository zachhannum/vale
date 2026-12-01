//! Gray longwave on levels (Frierson et al. 2006, section 2a) and the two
//! bands of the shortwave of tier 1 (Donohoe and Battisti 2011) with the
//! light split between the levels and the ground. PLAN 4.1 and 4.2.

use super::{BANDS, CP, Physics, SIGMA};

/// The column water vapor, in kg/m².
pub fn column_water(q: &[f64], p_half: &[f64], g: f64) -> f64 {
    q.iter()
        .enumerate()
        .map(|(k, &q)| q * (p_half[k + 1] - p_half[k]))
        .sum::<f64>()
        / g
}

/// The flux optical depth `τ` at the half levels, from the top, in `tau`
/// (`L + 1` values). `dry` is the dry optical depth at the reference
/// pressure (tier 1: `τ_0 + k_CO2 ln(c / c_0) + k_CH4 (√c − √c_0)`).
///
/// ```text
/// τ_s = 1.66 (p_s / p_0)^n [dry + k_H2O ln(1 + W / W_ref)]
/// τ_dry(σ) ∝ σ²,   τ_wv(σ) ∝ ∫ q σ dσ   (follows the q of the column)
/// ```
pub fn optical_depth(phys: &Physics, dry: f64, p_half: &[f64], q: &[f64], tau: &mut [f64]) {
    let l = q.len();
    let ps = p_half[l];
    let w = column_water(q, p_half, phys.g);
    let factor = phys.diffusivity * (ps / phys.p0).powf(phys.pressure_exponent);
    let dry_part = factor * dry.max(0.0);
    let wet_part = factor * phys.k_h2o * (1.0 + w / phys.w_ref).ln();
    // The weight of the water follows q σ; `tau[k]` holds the running sum.
    let total: f64 = (0..l)
        .map(|k| {
            let p = 0.5 * (p_half[k] + p_half[k + 1]);
            q[k] * p * (p_half[k + 1] - p_half[k])
        })
        .sum();
    tau[0] = 0.0;
    let mut sum = 0.0;
    for k in 0..l {
        let p = 0.5 * (p_half[k] + p_half[k + 1]);
        sum += q[k] * p * (p_half[k + 1] - p_half[k]);
        let sigma = p_half[k + 1] / ps;
        let wet = if total > 0.0 { sum / total } else { 0.0 };
        tau[k + 1] = dry_part * sigma * sigma + wet_part * wet;
    }
}

/// The result of the longwave solve, in W/m².
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LongwaveOut {
    pub olr: f64,
    pub down_surface: f64,
    pub up_surface: f64,
}

/// The gray two-stream solve with the exact transmissivity of each layer and
/// the Planck source at the layer temperature. `cloud` is the cloud fraction
/// of each layer; a cloudy layer has `t = (1 − c) e^{−Δτ} + c e^{−Δτ − τ_cl}`.
/// `heating` gets the tendency of `T` in K/s. `up` and `down` (`L + 1`) get
/// the fluxes; the net upward flux is `up − down`.
pub fn longwave(
    phys: &Physics,
    p_half: &[f64],
    tau: &[f64],
    cloud: &[f64],
    t: &[f64],
    surface_t4: f64,
    up: &mut [f64],
    down: &mut [f64],
    heating: &mut [f64],
) -> LongwaveOut {
    let l = t.len();
    down[0] = 0.0;
    for k in 0..l {
        let trans = layer_transmissivity(phys, tau[k + 1] - tau[k], cloud[k]);
        let b = SIGMA * t[k].powi(4);
        down[k + 1] = down[k] * trans + b * (1.0 - trans);
    }
    up[l] = SIGMA * surface_t4;
    for k in (0..l).rev() {
        let trans = layer_transmissivity(phys, tau[k + 1] - tau[k], cloud[k]);
        let b = SIGMA * t[k].powi(4);
        up[k] = up[k + 1] * trans + b * (1.0 - trans);
    }
    for k in 0..l {
        let net_below = up[k + 1] - down[k + 1];
        let net_above = up[k] - down[k];
        heating[k] = (net_below - net_above) * phys.g / (CP * (p_half[k + 1] - p_half[k]));
    }
    LongwaveOut {
        olr: up[0],
        down_surface: down[l],
        up_surface: up[l],
    }
}

/// The transmissivity of a layer of optical depth `dtau` with the cloud
/// fraction `c` (PLAN 4.1).
pub fn layer_transmissivity(phys: &Physics, dtau: f64, c: f64) -> f64 {
    let clear = (-dtau).exp();
    (1.0 - c) * clear + c * clear * (-phys.tau_cloud).exp()
}

/// The result of the shortwave solve, in W/m² per band where it says so.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShortwaveOut {
    /// The light that the air absorbs, the clear and the cloudy part.
    pub air: f64,
    /// The first pass of the light to the ground, `S (1 − R − A)`, per band.
    pub down_surface: [f64; BANDS],
    /// The reflection `R` of the air, per band.
    pub reflectance: [f64; BANDS],
}

/// The two bands of the shortwave. `insolation` is the flux at the top in
/// each band and `cover` the total cloud cover `C`. `heating` gets the tendency of `T` in K/s.
///
/// ```text
/// R = R_clear + r_cl C,   A = A_clear sqrt(W / W_ref) + a_cl C
/// the ground absorbs S (1 − R − A)(1 − α)/(1 − α R)
/// ```
///
/// `A` is limited so that `R + A ≤ 1`. The clear part goes to the levels in
/// proportion to `q δp`, the cloud part in proportion to `c δp`.
pub fn shortwave(
    phys: &Physics,
    p_half: &[f64],
    q: &[f64],
    cloud: &[f64],
    cover: f64,
    insolation: [f64; BANDS],
    heating: &mut [f64],
) -> ShortwaveOut {
    let l = q.len();
    let w = column_water(q, p_half, phys.g);
    let wet = (w / phys.w_ref).max(0.0).sqrt();
    let mut out = ShortwaveOut::default();
    heating.iter_mut().for_each(|h| *h = 0.0);
    let wq: f64 = (0..l).map(|k| q[k] * (p_half[k + 1] - p_half[k])).sum();
    let wc: f64 = (0..l).map(|k| cloud[k] * (p_half[k + 1] - p_half[k])).sum();
    for b in 0..BANDS {
        let s = insolation[b];
        let r = (phys.r_clear[b] + phys.r_cloud[b] * cover).min(1.0);
        let clear = phys.a_clear[b] * wet;
        let cloudy = phys.a_cloud[b] * cover;
        let room = (1.0 - r).max(0.0);
        let scale = if clear + cloudy > room {
            room / (clear + cloudy)
        } else {
            1.0
        };
        let (clear, cloudy) = (clear * scale, cloudy * scale);
        out.reflectance[b] = r;
        out.down_surface[b] = s * (1.0 - r - clear - cloudy);
        out.air += s * (clear + cloudy);
        for k in 0..l {
            let dp = p_half[k + 1] - p_half[k];
            // With no vapor or no cloud, the part goes to the levels by mass.
            let by_mass = dp / (p_half[l] - p_half[0]);
            let wet_share = if wq > 0.0 { q[k] * dp / wq } else { by_mass };
            let cloud_share = if wc > 0.0 {
                cloud[k] * dp / wc
            } else {
                by_mass
            };
            let share = s * clear * wet_share + s * cloudy * cloud_share;
            heating[k] += share * phys.g / (CP * dp);
        }
    }
    out
}
