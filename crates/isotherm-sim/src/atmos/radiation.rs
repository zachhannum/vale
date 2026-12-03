//! Gray longwave on levels (Frierson et al. 2006, section 2a) and the two
//! bands of the shortwave of tier 1 (Donohoe and Battisti 2011) with the
//! light split between the levels and the ground. PLAN 4.1 and 4.2.

use super::{BANDS, CP, Physics, R_D, SIGMA};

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
/// part that does not follow the water. It is the optical depth of the
/// non-window band.
pub const BYRNE_A: f64 = 0.8678;
/// The constant `b` of the same scheme, for `q` in kg/kg, as published for
/// a model without clouds.
pub const BYRNE_B: f64 = 1997.9;
/// The dry optical depth of the tier 1 gases of the Earth preset
/// (`Params::tau0`, with the reference CO2 and CH4).
pub const DRY_EARTH: f64 = 0.276;

/// The window band, in cm⁻¹: 8 to 12 µm, the usual definition of the
/// atmospheric window.
const WINDOW_LO: f64 = 1.0e4 / 12.0;
const WINDOW_HI: f64 = 1.0e4 / 8.0;
/// The first radiation constant `2π h c²` in W m² and the second, `hc/k`,
/// in m K (CODATA 2018).
const PLANCK_C1: f64 = 3.741_771_852e-16;
const PLANCK_C2: f64 = 1.438_776_877e-2;
/// The nodes and weights of the Gauss-Legendre quadrature of 6 points on
/// [−1, 1] (Abramowitz and Stegun, Table 25.4), the positive half.
const GL_X: [f64; 3] = [
    0.238_619_186_083_196_9,
    0.661_209_386_466_264_5,
    0.932_469_514_203_152,
];
const GL_W: [f64; 3] = [
    0.467_913_934_572_691,
    0.360_761_573_048_138_6,
    0.171_324_492_379_170_4,
];

/// The ozone band in the window, in cm⁻¹ (OZONE_BAND_SOURCE).
const OZONE_LO: f64 = 980.0;
const OZONE_HI: f64 = 1100.0;
/// The flux transmittance of ozone in the ozone band as a sum of three
/// terms, `Σ a_i exp(−k_i ∫ (p / 25 hPa)^m_i du)`, with `u` in cm NTP: a
/// fit to the table of the band 980 to 1100 cm⁻¹ of Chou et al. (2001,
/// NASA TM-2001-104606 Vol. 19, Sect. 4.2, Table 8) at 250 K, as the table
/// is in the code of Chou (module_ra_goddard of WRF). The table is of the
/// flux, so the diffusivity is in `k_i`. The fit is our own: RMS error 0.005
/// over 1 to 316 hPa and 1e-6 to 1 cm NTP.
pub const OZONE_TERMS: [[f64; 3]; 3] = [
    [0.5887, 0.168, 0.483],
    [0.3239, 2.513, 0.559],
    [0.0863, 33.59, 0.189],
];
/// The reference pressure of the fit, in Pa.
pub const OZONE_P_REF: f64 = 2500.0;

/// The share of the Planck emission `σT⁴` that falls in the window band,
/// `f_w(T) = ∫ π B_ν dν / σ T⁴`, by the quadrature of 6 points.
pub fn window_share(t: f64) -> f64 {
    band_share(t, WINDOW_LO, WINDOW_HI)
}

/// The share of the Planck emission that falls in the ozone band.
pub fn ozone_share(t: f64) -> f64 {
    band_share(t, OZONE_LO, OZONE_HI)
}

/// The share of the Planck emission in the band from `lo` to `hi` cm⁻¹.
fn band_share(t: f64, lo: f64, hi: f64) -> f64 {
    let t = t.max(20.0);
    let (lo, hi) = (lo * 100.0, hi * 100.0);
    let (mid, half) = (0.5 * (hi + lo), 0.5 * (hi - lo));
    let f = |nu: f64| PLANCK_C1 * nu.powi(3) / ((PLANCK_C2 * nu / t).exp() - 1.0);
    let mut sum = 0.0;
    for i in 0..3 {
        sum += GL_W[i] * (f(mid + half * GL_X[i]) + f(mid - half * GL_X[i]));
    }
    sum * half / (SIGMA * t.powi(4))
}

/// The coefficient of the water vapor continuum at the reference, in m²/kg
/// (Williams 2025, arXiv 2508.09353, Table 1 and Eq. 6, `κ_cnt1`), the
/// reference temperature in K, the saturation vapor pressure there in Pa
/// (`610.78 exp(−(L / R_v)(1 / T − 1 / 273.16))`, `L = 2.5e6` J/kg; the paper
/// does not state it, this is our reading), the temperature scaling in 1/K
/// (Eq. 9, after Mlawer et al. 1997) and the diffusivity factor (Sect. 2.1).
const CONTINUUM_KAPPA: f64 = 0.004;
const CONTINUUM_T_REF: f64 = 260.0;
const CONTINUUM_PV_REF: f64 = 223.85;
const CONTINUUM_SIGMA: f64 = 0.02;
const DIFFUSIVITY_WINDOW: f64 = 1.5;

/// The flux optical depth `τ` at the half levels, from the top, in `tau`
/// (non-window band) and `tau_w` (window band), `L + 1` values each. `dry`
/// is the dry optical depth at the reference pressure (tier 1:
/// `τ_0 + k_CO2 ln(c / c_0) + k_CH4 (√c − √c_0)`).
///
/// With the Frierson profile (`gray_profile`) there is one gray band: `tau` is
///
/// ```text
/// τ(σ) = f_l σ + (1 − f_l) σ⁴   times  diffusivity (p_s / p_0)^n dry
/// ```
///
/// and `tau_w` is zero. Otherwise there are two bands. The non-window band is
/// the gray scheme of Byrne and O'Gorman (2013), in `σ = p / p_s`:
///
/// ```text
/// dτ/dσ = a μ + b q,   τ_s = a μ + b g W / p_s
/// ```
///
/// `μ = dry / dry_earth` scales the part without water with the gases of the
/// world. This scaling is our own construction; the paper has `μ = 1`. The
/// window band has only the water vapor continuum of Williams (2025):
///
/// ```text
/// dτ_w = D κ q (p_v / p_v,ref) exp(0.02 (260 − T)) dp / g
/// ```
///
/// The join of the gray scheme with the continuum in a window band, with
/// the window share `f_w(T)` of the emission, is our own construction.
pub fn optical_depth(
    phys: &Physics,
    dry: f64,
    p_half: &[f64],
    q: &[f64],
    t: &[f64],
    tau: &mut [f64],
    tau_w: &mut [f64],
) {
    let l = q.len();
    let ps = p_half[l];
    tau_w.iter_mut().for_each(|x| *x = 0.0);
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
        let dp = p_half[k + 1] - p_half[k];
        let qk = q[k].max(0.0);
        tau[k + 1] = tau[k] + (BYRNE_A * mu + BYRNE_B * qk) * dp / ps;
        let p = 0.5 * (p_half[k] + p_half[k + 1]);
        let pv = qk * p / (0.622 + 0.378 * qk);
        let kappa = CONTINUUM_KAPPA
            * (pv / CONTINUUM_PV_REF)
            * (CONTINUUM_SIGMA * (CONTINUUM_T_REF - t[k])).exp();
        tau_w[k + 1] = tau_w[k] + DIFFUSIVITY_WINDOW * kappa * qk * dp / phys.g;
    }
}

/// The result of the longwave solve, in W/m².
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LongwaveOut {
    pub olr: f64,
    pub down_surface: f64,
    pub up_surface: f64,
}

/// The length of the work space of [`longwave`] for `l` levels.
pub fn lw_work_len(l: usize) -> usize {
    7 * l + 4
}

/// The two-stream solve of one band with the exact transmissivity of each
/// layer and a Planck source that is linear in `τ` across the layer. `src`
/// is the source of each layer (the mean over the layer), `ground` the
/// source of the ground. The slope of the source is the slope between the
/// middles of the layers in `τ`, limited by the monotonized central limiter
/// (one-sided at the top and the ground). The source term of the layer is
/// `B_1 − B_0 t − (B_1 − B_0)(1 − t)/Δτ` going down and the mirror image
/// going up, with `B_0` and `B_1` the source at its top and its bottom. A
/// thin layer thus emits `2 Δτ B` of its own temperature, and a layer cannot
/// cool far below the skin temperature.
///
/// The flux runs in two streams, one in the clear part and one in the cloudy
/// part of each layer, with `Δτ + τ_cl` in the cloudy part. At each
/// interface the streams split by the overlap of the cloud fractions `a`
/// above and `b` below: the clouds of adjacent layers overlap as much as
/// they can, and the flux is even across each part (Geleyn and Hollingsworth
/// 1979). A clear layer thus mixes the streams, and the clouds of groups
/// apart overlap at random. [`total_cover`](super::clouds::total_cover) gives
/// the same cover.
#[allow(clippy::too_many_arguments)]
fn solve_band(
    tau: &[f64],
    tau_cl: &[f64],
    cloud: &[f64],
    src: &[f64],
    ground: f64,
    up: &mut [f64],
    down: &mut [f64],
    bint: &mut [f64],
) {
    let l = src.len();
    let b = |k: usize| src[k];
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
    // The transmissivity and `(1 − t) / Δτ` of the clear or the cloudy part.
    let layer = |k: usize, cloudy: bool| {
        let dtau = tau[k + 1] - tau[k] + if cloudy { tau_cl[k] } else { 0.0 };
        let trans = (-dtau).exp();
        let phi = if dtau > 1e-9 {
            (1.0 - trans) / dtau
        } else {
            1.0 - 0.5 * dtau
        };
        (trans, phi)
    };
    let frac = |k: usize| cloud[k].clamp(0.0, 1.0);
    // The streams are area-weighted fluxes: (cloudy, clear).
    let (mut cld, mut clr) = (0.0, 0.0);
    let mut a = 0.0;
    down[0] = 0.0;
    for k in 0..l {
        let c = frac(k);
        (cld, clr) = overlap(cld, clr, a, c);
        let (b0, b1) = edges(k);
        let (t0, p0) = layer(k, false);
        let (t1, p1) = layer(k, true);
        clr = (clr * t0 + (1.0 - c) * (b1 - b0 * t0 - (b1 - b0) * p0)).max(0.0);
        cld = (cld * t1 + c * (b1 - b0 * t1 - (b1 - b0) * p1)).max(0.0);
        down[k + 1] = clr + cld;
        a = c;
    }
    up[l] = ground;
    let (mut cld, mut clr) = (0.0, ground);
    let mut a = 0.0;
    for k in (0..l).rev() {
        let c = frac(k);
        (cld, clr) = overlap(cld, clr, a, c);
        let (b0, b1) = edges(k);
        let (t0, p0) = layer(k, false);
        let (t1, p1) = layer(k, true);
        clr = (clr * t0 + (1.0 - c) * (b0 - b1 * t0 + (b1 - b0) * p0)).max(0.0);
        cld = (cld * t1 + c * (b0 - b1 * t1 + (b1 - b0) * p1)).max(0.0);
        up[k] = clr + cld;
        a = c;
    }
}

/// The split of the streams `(cloudy, clear)` of a layer with the cloud
/// fraction `a` into the next layer with the fraction `b`, with maximum
/// overlap and an even flux across each part (Geleyn and Hollingsworth
/// 1979). The sum of the streams is kept.
pub fn overlap(cld: f64, clr: f64, a: f64, b: f64) -> (f64, f64) {
    let m = a.min(b);
    let cld_cld = if a > 1e-12 { cld * m / a } else { 0.0 };
    let clr_cld = if a < 1.0 - 1e-12 {
        clr * (b - m) / (1.0 - a)
    } else {
        0.0
    };
    (cld_cld + clr_cld, cld - cld_cld + clr - clr_cld)
}

/// The longwave of three bands, each solved by `solve_band`: the window band
/// without the ozone band (`tau_w`, the share `f_w(T) − f_o(T)` of the
/// emission), the ozone band (`tau_w` and the ozone of [`OZONE_TERMS`], the
/// share `f_o`), and the rest (`tau`, the share `1 − f_w`). `cloud` is the cloud fraction of each layer and `q` the humidity; the
/// cloud optical depth of [`cloud_depths`] is the same in both bands. `surface_t4`
/// is the mean of `T⁴` of the ground; its window share is that of the
/// temperature of this mean. With the Frierson profile there is one band.
/// `heating` gets the tendency of `T` in K/s. `up` and `down` (`L + 1`) get
/// the fluxes; the net upward flux is `up − down`. `work` has
/// [`lw_work_len`] values.
#[allow(clippy::too_many_arguments)]
pub fn longwave(
    phys: &Physics,
    p_half: &[f64],
    tau: &[f64],
    tau_w: &[f64],
    cloud: &[f64],
    q: &[f64],
    t: &[f64],
    surface_t4: f64,
    up: &mut [f64],
    down: &mut [f64],
    work: &mut [f64],
    heating: &mut [f64],
) -> LongwaveOut {
    let l = t.len();
    let (bint, rest) = work.split_at_mut(l + 1);
    let (src_w, rest) = rest.split_at_mut(l);
    let (src_n, rest) = rest.split_at_mut(l);
    let (src_o, rest) = rest.split_at_mut(l);
    let (tau_o, rest) = rest.split_at_mut(l + 1);
    let (up_w, down_w) = rest.split_at_mut(l + 1);
    // The cloud optical depth of each layer, in `heating` until the end.
    cloud_depths(phys, p_half, q, t, cloud, heating);
    let tau_cl: &[f64] = heating;
    let windowed = phys.gray_profile.is_none();
    for k in 0..l {
        let b = SIGMA * t[k].powi(4);
        let (f, fo) = if windowed {
            (window_share(t[k]), ozone_share(t[k]))
        } else {
            (0.0, 0.0)
        };
        src_w[k] = b * (f - fo);
        src_o[k] = b * fo;
        src_n[k] = b * (1.0 - f);
    }
    let ground = SIGMA * surface_t4;
    let (fg, fgo) = if windowed {
        let ts = surface_t4.max(0.0).powf(0.25);
        (window_share(ts), ozone_share(ts))
    } else {
        (0.0, 0.0)
    };
    solve_band(
        tau,
        tau_cl,
        cloud,
        src_n,
        ground * (1.0 - fg),
        up,
        down,
        bint,
    );
    if windowed {
        solve_band(
            tau_w,
            tau_cl,
            cloud,
            src_w,
            ground * (fg - fgo),
            up_w,
            down_w,
            bint,
        );
        for k in 0..=l {
            up[k] += up_w[k];
            down[k] += down_w[k];
        }
        // The ozone band: one solve for each term of the transmittance,
        // with the share `a_i` of the band.
        for [a, kappa, m] in OZONE_TERMS {
            tau_o[0] = 0.0;
            let mut u_top = 0.0;
            for k in 0..l {
                let u_bot = ozone_above(phys, p_half[k + 1]);
                let p = 0.5 * (p_half[k] + p_half[k + 1]);
                let path = (p / OZONE_P_REF).powf(m) * (u_bot - u_top);
                tau_o[k + 1] = tau_o[k] + phys.ozone_lw * kappa * path;
                u_top = u_bot;
            }
            for k in 0..=l {
                tau_o[k] += tau_w[k];
            }
            // The solve is linear in the sources, so the share scales the fluxes.
            solve_band(
                tau_o,
                tau_cl,
                cloud,
                src_o,
                ground * fgo,
                up_w,
                down_w,
                bint,
            );
            for k in 0..=l {
                up[k] += a * up_w[k];
                down[k] += a * down_w[k];
            }
        }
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

/// The scale height of the cloud water, `a ln(1 + b W)` with `W` the column
/// water vapor in kg/m²: `a` = 700 m and `b` = 1 m²/kg (Kiehl et al. 1998,
/// Eq. 4).
pub const CLOUD_HEIGHT_A: f64 = 700.0;
/// The diffusivity factor `D` of the cloud emissivity (Kiehl et al. 1998,
/// Eq. 13, after Stephens 1984).
pub const CLOUD_DIFFUSIVITY: f64 = 1.66;
/// The longwave absorption coefficient of liquid cloud water, in m²/g
/// (Kiehl et al. 1998, Eq. 14: `D κ_l` = 0.15).
pub const CLOUD_KAPPA_LIQUID: f64 = 0.090361;

/// The share of the cloud water that is ice at `t` kelvin: 0 above −10 °C,
/// 1 below −30 °C, linear between (Kiehl et al. 1998, Eq. 7).
pub fn ice_share(t: f64) -> f64 {
    (-0.05 * (t - 273.15 + 10.0)).clamp(0.0, 1.0)
}

/// The effective radius of the ice particles in µm at the pressure share
/// `p / p_s`: 10 µm below the share 0.4, linear to 30 µm at the top
/// (Kiehl et al. 1998, Eq. 6 with `rei_max` = 30, `rei_min` = 10,
/// `p_high` = 0.4, `p_low` = 0).
pub fn ice_radius(sigma: f64) -> f64 {
    if sigma > 0.4 {
        10.0
    } else {
        30.0 - 20.0 * sigma / 0.4
    }
}

/// The in-cloud water path in g/m² of each cloudy layer in `out`, after
/// CCM3 (Kiehl et al. 1998): the in-cloud water density is
/// `ρ_l0 exp(−z / h)` at the height `z` of the middle of the layer above the
/// ground, with `h = 700 m · ln(1 + W)`, and the water path is that density
/// times the thickness of the layer. A layer with no cloud has 0.
pub fn cloud_water(
    phys: &Physics,
    p_half: &[f64],
    q: &[f64],
    t: &[f64],
    cloud: &[f64],
    out: &mut [f64],
) {
    let l = cloud.len();
    let g = phys.g;
    let h = CLOUD_HEIGHT_A * (1.0 + column_water(q, p_half, g)).ln();
    let mut z = 0.0;
    for k in (0..l).rev() {
        let dz = R_D * t[k] / g * (p_half[k + 1] / p_half[k].max(1e-9)).ln();
        let zm = z + 0.5 * dz;
        z += dz;
        out[k] = if cloud[k] <= 0.0 || h <= 0.0 {
            0.0
        } else {
            phys.cloud_water * (-zm / h).exp() * dz
        };
    }
}

/// The longwave optical depth `D κ CWP` of each cloudy layer in `out`, with
/// the water path of [`cloud_water`]. The absorption coefficient mixes the
/// liquid `κ_l` and the ice `κ_i = 0.005 + 1 / r_ei` (m²/g, `r_ei` in µm;
/// Kiehl et al. 1998, Eq. 15) by the ice share of the temperature of the
/// layer.
pub fn cloud_depths(
    phys: &Physics,
    p_half: &[f64],
    q: &[f64],
    t: &[f64],
    cloud: &[f64],
    out: &mut [f64],
) {
    cloud_water(phys, p_half, q, t, cloud, out);
    let p_s = p_half[cloud.len()];
    for (k, d) in out.iter_mut().enumerate() {
        let fi = ice_share(t[k]);
        let sigma = 0.5 * (p_half[k] + p_half[k + 1]) / p_s;
        let kappa = CLOUD_KAPPA_LIQUID * (1.0 - fi) + (0.005 + 1.0 / ice_radius(sigma)) * fi;
        *d *= CLOUD_DIFFUSIVITY * kappa;
    }
}

/// The asymmetry factor of the cloud droplets in the reflectance of a cloud
/// (NASA TM 83901, Sect. 2.7).
pub const CLOUD_ASYMMETRY: f64 = 0.85;

/// The shortwave optical depth of a cloud of the water path `cwp` (g/m²) of
/// the ice share `fi`: `τ = 3 CWP / (2 ρ r_e)` (Stephens 1978), with the
/// liquid radius `cloud_radius` and the ice radius of [`ice_radius`] at the
/// pressure share `sigma`, and the densities of water and ice.
pub fn cloud_sw_depth(phys: &Physics, cwp: f64, fi: f64, sigma: f64) -> f64 {
    1.5 * cwp * ((1.0 - fi) / phys.cloud_radius + fi / (0.917 * ice_radius(sigma)))
}

/// The reflectance of the clouds of a column, per unit of cover: the
/// two-stream reflectance of a conservative layer for diffuse light,
/// `R = x / (1 + x)` with `x = 0.75 (1 − g) χ τ_c` (Sagan and Pollack 1967,
/// as in NASA TM 83901, Sect. 2.7). `τ_c = Σ c_k τ_k / C` is the mean
/// in-cloud optical depth of the cover `C`, which keeps the water of the
/// column, and `χ` is the reduction of the optical depth of a cloud that is
/// not uniform (Cahalan et al. 1994).
pub fn cloud_reflectance(
    phys: &Physics,
    p_half: &[f64],
    q: &[f64],
    t: &[f64],
    cloud: &[f64],
    cover: f64,
) -> f64 {
    if cover <= 0.0 {
        return 0.0;
    }
    let l = cloud.len();
    let mut cwp = vec![0.0; l];
    cloud_water(phys, p_half, q, t, cloud, &mut cwp);
    let p_s = p_half[l];
    let mut sum = 0.0;
    for k in 0..l {
        if cwp[k] > 0.0 {
            let sigma = 0.5 * (p_half[k] + p_half[k + 1]) / p_s;
            sum += cloud[k].clamp(0.0, 1.0) * cloud_sw_depth(phys, cwp[k], ice_share(t[k]), sigma);
        }
    }
    let x = 0.75 * (1.0 - CLOUD_ASYMMETRY) * phys.cloud_inhomogeneity * sum / cover;
    x / (1.0 + x)
}

/// The absorption of ozone as a share of the flux at the top, for the path
/// `x` in cm NTP: the visible (Chappuis) part and the ultraviolet (Hartley
/// and Huggins) part of Lacis and Hansen (1974), as given in NASA TM 83901
/// (Sect. 2.3, Eq. 2.3.1 and the function AOZONE of its listing).
pub fn ozone_absorption(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    0.02118 * x / (1.0 + 0.042 * x + 0.000323 * x * x)
        + 1.08173 * x / (1.0 + 138.57 * x).powf(0.805)
        + 0.0658 * x / (1.0 + (103.63 * x).powi(3))
}

/// The absorption of water vapor as a share of the flux at the top, for the
/// effective path `y` in cm: Lacis and Hansen (1974), as given in NASA TM
/// 83901, Sect. 2.4, Eq. 2.4.1.
pub fn water_absorption(y: f64) -> f64 {
    if y <= 0.0 {
        return 0.0;
    }
    2.9 * y / ((1.0 + 141.5 * y).powf(0.635) + 5.925 * y)
}

/// The magnification of the slant path and of the refraction of the direct
/// beam, `M = 35 / sqrt(1224 μ0² + 1)` (Lacis and Hansen 1974, as given in
/// NASA TM 83901, Sect. 2.1).
pub fn magnification(mu0: f64) -> f64 {
    35.0 / (1224.0 * mu0 * mu0 + 1.0).sqrt()
}

/// The ozone above the pressure `p` in cm NTP, the profile of Green (1964)
/// in the form `u(z) = a (1 + e^(−b/c)) / (1 + e^((z − b)/c))` that Lacis
/// and Hansen (1974) use. The values `a` = 0.3 cm (the Earth mean column),
/// `b` = 20 km and `c` = 5 km, and the height `z = H ln(p0 / p)` with the
/// fixed scale height `H` = 7.3 km (R T / g at 250 K), are our choice; the sources at hand do not
/// give them.
pub fn ozone_above(phys: &Physics, p: f64) -> f64 {
    const A: f64 = 0.3;
    const B: f64 = 20.0e3;
    const C: f64 = 5.0e3;
    const H: f64 = 7.3e3;
    if p <= 0.0 {
        return 0.0;
    }
    let z = H * (phys.p0 / p).ln();
    A * (1.0 + (-B / C).exp()) / (1.0 + ((z - B) / C).exp())
}

/// The reference temperature of the scaled water path, in K (our choice).
const WATER_T0: f64 = 273.0;

/// The effective water path of each layer in cm for the absorption of
/// Lacis and Hansen (1974): `q (p / p0) sqrt(T0 / T) δp / g`. TM 83901
/// (Sect. 2.4) scales the path by `p` and by `1 / sqrt(T)`; `p0` and `T0`
/// are our choice.
fn water_paths(phys: &Physics, p_half: &[f64], q: &[f64], t: &[f64], out: &mut [f64]) {
    for k in 0..q.len() {
        let dp2 = p_half[k + 1].powi(2) - p_half[k].powi(2);
        let scale = (WATER_T0 / t[k].max(100.0)).sqrt();
        // kg/m² to cm: 0.1.
        out[k] = 0.1 * q[k].max(0.0) * scale * dp2 / (2.0 * phys.p0 * phys.g);
    }
}

/// The result of the shortwave solve, in W/m² per band where it says so.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShortwaveOut {
    /// The light that the air absorbs, the clear and the cloudy part.
    pub air: f64,
    /// The first pass of the light to the ground, `S (1 − R − A)`, per band.
    pub down_surface: [f64; BANDS],
    /// The reflection of the air that leaves at the top, per band: `R` less
    /// what the air absorbs of the reflected beam.
    pub reflectance: [f64; BANDS],
}

/// The cosine of the zenith angle of the shortwave of the model. The column
/// gets the mean flux of the day, so the absorption uses one effective angle:
/// 0.5 is the mean of `μ0` over the lit half of the globe.
pub const MU0_EFFECTIVE: f64 = 0.5;

/// The two bands of the shortwave. `insolation` is the flux at the top in
/// each band and `cover` the total cloud cover `C`. `heating` gets the tendency of `T` in K/s.
///
/// Visible band: the ozone absorbs. Infrared band: the water vapor
/// absorbs, after Lacis and Hansen (1974): the absorbed share `A(x)` of the
/// flux at the top for the path `x` along the slant, `M` times the path above a level
/// for the direct beam. The beam that the air reflects goes up through the
/// path from its reflector: `M y_r + 1.66 (y_r − y)` (TM 83901, Sect. 2.4). The reflectors are the cloud top, for the cloud reflection,
/// and the ground, for the clear air. The ground that the first pass reaches
/// reflects a beam too; the column handles it and the air does not absorb it.
/// `A` is a share of the whole flux of the Sun; the band takes
/// `A / share of the Sun in the band`, so for the Sun the absorbed flux is `A`.
///
/// The clear air above the cloud top does not feel the cloud. Below it the
/// clear absorption of the direct beam is scaled by the flux that the cloud
/// passes, `1 − r_cl C − a_cl C`. The cloud adds `R = r_clear + r_cl C` of
/// reflection and `a_cl C` of absorption, in proportion to `c δp`.
///
/// The sum of the levels, the ground and the reflection is the insolation.
/// `R + A ≤ 1` holds by a scale of the absorption.
#[allow(clippy::too_many_arguments)]
pub fn shortwave(
    phys: &Physics,
    p_half: &[f64],
    q: &[f64],
    t: &[f64],
    cloud: &[f64],
    cover: f64,
    insolation: [f64; BANDS],
    mu0: f64,
    heating: &mut [f64],
) -> ShortwaveOut {
    let l = q.len();
    let mut out = ShortwaveOut::default();
    heating.iter_mut().for_each(|h| *h = 0.0);
    let wc: f64 = (0..l).map(|k| cloud[k] * (p_half[k + 1] - p_half[k])).sum();
    if phys.gray_profile.is_some() {
        for b in 0..BANDS {
            let s = insolation[b];
            let r = (phys.r_clear[b] + phys.r_cloud[b] * cover).min(1.0);
            let cloudy = phys.a_cloud[b] * cover;
            let clear = phys.a_clear[b];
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
            // The beam of Frierson (2007, Eq. 16 and 18):
            // D_S = S exp(−τ_S0 σ⁴), with `a_clear` the share absorbed in all.
            let tau0 = -(1.0 - clear.min(0.999)).ln();
            let ps = p_half[l];
            let beam = |k: usize| (-tau0 * (p_half[k] / ps).powi(4)).exp();
            for k in 0..l {
                let dp = p_half[k + 1] - p_half[k];
                heating[k] += s * (beam(k) - beam(k + 1)) * phys.g / (CP * dp);
            }
        }
        return out;
    }

    // The paths above each edge, in cm.
    let m = magnification(mu0.max(0.01));
    let mut y = vec![0.0; l + 1];
    let mut dy = vec![0.0; l];
    water_paths(phys, p_half, q, t, &mut dy);
    for k in 0..l {
        y[k + 1] = y[k] + dy[k];
    }
    let u: Vec<f64> = (0..=l).map(|n| ozone_above(phys, p_half[n])).collect();
    // The shares of the Sun in the bands.
    let vis_sun = isotherm_world::black_body_fraction(isotherm_world::VISIBLE_EDGE_M, 5772.0);
    let share = [vis_sun, 1.0 - vis_sun];
    // The first layer with cloud; the layers from it down are below the top.
    let top = (0..l).find(|&k| cloud[k] > 0.0);
    let r_cl = cloud_reflectance(phys, p_half, q, t, cloud, cover);
    for b in 0..BANDS {
        let s = insolation[b];
        let rc = (r_cl * cover).min(1.0);
        let r = (phys.r_clear[b] + rc).min(1.0);
        let ac = phys.a_cloud[b] * cover;
        let pass = (1.0 - rc - ac).max(0.0);
        let a_of = |x: f64| {
            if b == 0 {
                ozone_absorption(x) / share[0]
            } else {
                water_absorption(x) / share[1]
            }
        };
        let path = |n: usize| if b == 0 { u[n] } else { y[n] };
        let back = if b == 0 { 1.9 } else { 1.66 };
        // The absorption of the direct beam in each layer, as a share of the
        // flux at the top of the band.
        let mut clear_dir = vec![0.0; l];
        for k in 0..l {
            let f = if top.is_some_and(|c| k >= c) {
                pass
            } else {
                1.0
            };
            clear_dir[k] = f * (a_of(m * path(k + 1)) - a_of(m * path(k)));
        }
        // The absorption of the beams that go up from the reflectors.
        let mut refl = vec![0.0; l];
        let mut add_refl = |edge: usize, flux: f64| {
            if flux <= 0.0 {
                return;
            }
            let pr = path(edge);
            for k in 0..edge {
                let x_top = m * pr + back * (pr - path(k));
                let x_bot = m * pr + back * (pr - path(k + 1));
                refl[k] += flux * (a_of(x_top) - a_of(x_bot));
            }
        };
        add_refl(l, phys.r_clear[b] * pass * pass);
        if let Some(c) = top {
            add_refl(c, rc);
        }
        let dir: f64 = clear_dir.iter().sum::<f64>() + ac;
        let room = (1.0 - r).max(0.0);
        let scale = if dir > room { room / dir } else { 1.0 };
        let rsum: f64 = refl.iter().sum();
        let rscale = if rsum > r { r / rsum } else { 1.0 };
        out.reflectance[b] = r - rsum * rscale;
        out.down_surface[b] = s * (1.0 - r - dir * scale);
        for k in 0..l {
            let dp = p_half[k + 1] - p_half[k];
            let cloud_share = if wc > 0.0 {
                cloud[k] * dp / wc
            } else {
                dp / (p_half[l] - p_half[0])
            };
            let a = clear_dir[k] * scale + refl[k] * rscale + ac * scale * cloud_share;
            out.air += s * a;
            heating[k] += s * a * phys.g / (CP * dp);
        }
    }
    out
}
