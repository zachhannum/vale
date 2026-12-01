//! Gray longwave on levels (Frierson et al. 2006, section 2a) and the two
//! bands of the shortwave of tier 1 (Donohoe and Battisti 2011) with the
//! light split between the levels and the ground. PLAN 4.1 and 4.2.

use super::{BANDS, CP, Physics, SIGMA};

/// The share of the dry optical depth that is linear in `σ` (the `f_l` of
/// Frierson et al. 2006, Eq. 4), which shortens the radiative time of the
/// stratosphere.
pub const DRY_LINEAR: f64 = 0.1;

/// The column water vapor, in kg/m².
pub fn column_water(q: &[f64], p_half: &[f64], g: f64) -> f64 {
    q.iter()
        .enumerate()
        .map(|(k, &q)| q.max(0.0) * (p_half[k + 1] - p_half[k]))
        .sum::<f64>()
        / g
}

/// The constant `a` of the gray longwave optical depth of Byrne and
/// O'Gorman (2013, J. Climate 26, 4000-4016; Eq. 2.4 of Byrne 2014): the
/// part that does not follow the water.
pub const BYRNE_A: f64 = 0.8678;
/// The constant `b` of the same scheme, for `q` in kg/kg. Calibrated to a
/// clear-sky OLR of 265 W/m² for the column of Manabe and Wetherald (1967)
/// at 288 K; Byrne and O'Gorman (2013) give 1997.9 for a model without
/// clouds, which includes the longwave effect of clouds.
pub const BYRNE_B: f64 = 379.8;
/// The dry optical depth of the tier 1 gases of the Earth preset
/// (`Params::tau0`, with the reference CO2 and CH4).
pub const DRY_EARTH: f64 = 0.276;

/// The flux optical depth `τ` at the half levels, from the top, in `tau`
/// (`L + 1` values). `dry` is the dry optical depth at the reference
/// pressure (tier 1: `τ_0 + k_CO2 ln(c / c_0) + k_CH4 (√c − √c_0)`).
///
/// With the Frierson profile (`gray_profile`):
///
/// ```text
/// τ(σ) = f_l σ + (1 − f_l) σ⁴   times  diffusivity (p_s / p_0)^n dry
/// ```
///
/// Otherwise the scheme of Byrne and O'Gorman (2013), in `σ = p / p_s`:
///
/// ```text
/// dτ/dσ = a μ + b q,   τ_s = a μ + b g W / p_s
/// ```
///
/// `μ = dry / dry_earth` scales the part without water with the gases of the
/// world. This scaling is our own construction; the paper has `μ = 1`.
pub fn optical_depth(phys: &Physics, dry: f64, p_half: &[f64], q: &[f64], tau: &mut [f64]) {
    let l = q.len();
    let ps = p_half[l];
    if let Some(fl) = phys.gray_profile {
        let factor = phys.diffusivity * (ps / phys.p0).powf(phys.pressure_exponent);
        let dry_part = factor * dry.max(0.0);
        tau[0] = 0.0;
        for k in 0..l {
            let sigma = p_half[k + 1] / ps;
            tau[k + 1] = dry_part * (fl * sigma + (1.0 - fl) * sigma.powi(4));
        }
        return;
    }
    let mu = dry.max(0.0) / DRY_EARTH;
    tau[0] = 0.0;
    for k in 0..l {
        let dsigma = (p_half[k + 1] - p_half[k]) / ps;
        tau[k + 1] = tau[k] + (BYRNE_A * mu + BYRNE_B * q[k].max(0.0)) * dsigma;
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
/// a Planck source `σT⁴` that is linear in `τ` across the layer. The mean of
/// the source over a layer is the `B = σT⁴` of its level, and its slope is
/// the slope of `B` between the middles of the layers in `τ`, limited by the
/// monotonized central limiter (one-sided at the top and the ground). The
/// source term of the layer is `B_1 − B_0 t − (B_1 − B_0)(1 − t)/Δτ` going
/// down and the mirror image going up, with `B_0` and `B_1` the source at
/// its top and its bottom. A thin layer thus emits `2 Δτ σT⁴` of its own
/// temperature, and a layer cannot cool far below the skin temperature. `cloud` is the cloud fraction of each layer; a cloudy layer
/// has `t = (1 − c) e^{−Δτ} + c e^{−Δτ − τ_cl}` with the `τ_cl` of
/// [`cloud_depths`], and `Δτ = −ln t`.
/// `heating` gets the tendency of `T` in K/s. `up` and `down` (`L + 1`) get
/// the fluxes; the net upward flux is `up − down`. `bint` (`L + 1`) is work
/// space.
pub fn longwave(
    phys: &Physics,
    p_half: &[f64],
    tau: &[f64],
    cloud: &[f64],
    t: &[f64],
    surface_t4: f64,
    up: &mut [f64],
    down: &mut [f64],
    bint: &mut [f64],
    heating: &mut [f64],
) -> LongwaveOut {
    let l = t.len();
    let b = |k: usize| SIGMA * t[k].powi(4);
    let mid = |k: usize| 0.5 * (tau[k] + tau[k + 1]);
    let slope = |k0: usize, k1: usize| {
        let span = mid(k1) - mid(k0);
        if span > 1e-12 {
            (b(k1) - b(k0)) / span
        } else {
            0.0
        }
    };
    // `bint[k]` is `B_1 − B_0` of layer `k`.
    for k in 0..l {
        let s = match (k > 0, k + 1 < l) {
            (true, true) => {
                let (lo, hi) = (slope(k - 1, k), slope(k, k + 1));
                if lo * hi <= 0.0 {
                    0.0
                } else {
                    let m = (0.5 * (lo + hi))
                        .abs()
                        .min(2.0 * lo.abs())
                        .min(2.0 * hi.abs());
                    m.copysign(lo)
                }
            }
            (false, true) => slope(k, k + 1),
            (true, false) => slope(k - 1, k),
            (false, false) => 0.0,
        };
        let d = s * (tau[k + 1] - tau[k]);
        bint[k] = d.clamp(-2.0 * b(k), 2.0 * b(k));
    }
    bint[l] = 0.0;
    let edges = |k: usize| (b(k) - 0.5 * bint[k], b(k) + 0.5 * bint[k]);
    // The cloud optical depth of each layer, in `heating` until the end.
    cloud_depths(phys, p_half, cloud, heating);
    let tau_cl: &[f64] = heating;
    let layer = |k: usize| {
        let clear = (-(tau[k + 1] - tau[k])).exp();
        let trans = (1.0 - cloud[k]) * clear + cloud[k] * clear * (-tau_cl[k]).exp();
        let dtau = -trans.max(1e-300).ln();
        // (1 − t) / Δτ, with its limit for a thin layer.
        let phi = if dtau > 1e-9 {
            (1.0 - trans) / dtau
        } else {
            1.0 - 0.5 * dtau
        };
        (trans, phi)
    };
    down[0] = 0.0;
    for k in 0..l {
        let (trans, phi) = layer(k);
        let (b0, b1) = edges(k);
        down[k + 1] = (down[k] * trans + b1 - b0 * trans - (b1 - b0) * phi).max(0.0);
    }
    up[l] = SIGMA * surface_t4;
    for k in (0..l).rev() {
        let (trans, phi) = layer(k);
        let (b0, b1) = edges(k);
        up[k] = (up[k + 1] * trans + b0 - b1 * trans + (b1 - b0) * phi).max(0.0);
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

/// The cloud optical depth of each layer in `out`: each group of adjacent
/// cloudy layers, one cloud in the maximum overlap of `clouds::total_cover`,
/// has the optical depth `tau_cloud` of a cloud of tier 1, split between its
/// layers by mass.
pub fn cloud_depths(phys: &Physics, p_half: &[f64], cloud: &[f64], out: &mut [f64]) {
    let l = cloud.len();
    let mut k = 0;
    while k < l {
        if cloud[k] <= 0.0 {
            out[k] = 0.0;
            k += 1;
            continue;
        }
        let mut end = k;
        while end + 1 < l && cloud[end + 1] > 0.0 {
            end += 1;
        }
        let dp = p_half[end + 1] - p_half[k];
        for j in k..=end {
            out[j] = phys.tau_cloud * (p_half[j + 1] - p_half[j]) / dp;
        }
        k = end + 1;
    }
}

/// The transmissivity of a layer of optical depth `dtau` with the cloud
/// fraction `c`, for a cloud of one layer (PLAN 4.1).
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
    let gray = phys.gray_profile.is_some();
    let wet = if gray {
        1.0
    } else {
        (w / phys.w_ref).max(0.0).sqrt()
    };
    let mut out = ShortwaveOut::default();
    heating.iter_mut().for_each(|h| *h = 0.0);
    let wq: f64 = (0..l)
        .map(|k| q[k].max(0.0) * (p_half[k + 1] - p_half[k]))
        .sum();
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
        if gray {
            // The beam of Frierson (2007, Eq. 16 and 18):
            // D_S = S exp(−τ_S0 σ⁴), with `a_clear` the share absorbed in all.
            let tau0 = -(1.0 - clear.min(0.999)).ln();
            let ps = p_half[l];
            let beam = |k: usize| (-tau0 * (p_half[k] / ps).powi(4)).exp();
            for k in 0..l {
                let dp = p_half[k + 1] - p_half[k];
                heating[k] += s * (beam(k) - beam(k + 1)) * phys.g / (CP * dp);
            }
            continue;
        }
        for k in 0..l {
            let dp = p_half[k + 1] - p_half[k];
            // With no vapor or no cloud, the part goes to the levels by mass.
            let by_mass = dp / (p_half[l] - p_half[0]);
            let wet_share = if wq > 0.0 {
                q[k].max(0.0) * dp / wq
            } else {
                by_mass
            };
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
