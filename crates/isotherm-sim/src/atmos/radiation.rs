//! The longwave on levels (the Simple Spectral Model of Williams 2025, and the
//! gray scheme of Frierson et al. 2006) and the two bands of the shortwave of tier 1 (Donohoe and Battisti 2011) with the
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

/// The diffusivity factor of the Simple Spectral Model (Williams 2025, Sect.
/// 2.1).
pub const SSM_DIFFUSIVITY: f64 = 1.5;
/// The reference temperature, in K, and pressure, in Pa, of the absorption
/// coefficients (Williams 2025, Table 1).
const SSM_T_REF: f64 = 260.0;
const SSM_P_REF: f64 = 50_000.0;
/// The vapor pressure of the continuum reference, in Pa: the saturation
/// pressure at 260 K, `610.78 exp(−(L / R_v)(1 / T − 1 / 273.16))` with
/// `L = 2.5e6` J/kg and `R_v = 461.5` J/(kg K). The paper does not state it;
/// this is our reading of "RH 100 %" in its Table 1.
const SSM_PV_REF: f64 = 223.85;
/// The temperature scaling of the continuum, per K (Williams 2025, Eq. 9,
/// after Mlawer et al. 1997).
const SSM_CONTINUUM_SIGMA: f64 = 0.02;
/// The mass mixing ratio of CO2 per ppmv: `1e-6 × 44 / 29` (Williams 2025,
/// Sect. 2.1).
const SSM_CO2_MASS: f64 = 1e-6 * 44.0 / 29.0;
/// The H2O line coefficients `κ_rot`, `κ_vr` in m²/kg, and the decay lengths
/// `l_rot`, `l_vr1`, `l_vr2` in cm⁻¹ (Williams 2025, Table 1 and Eq. 4).
const KAPPA_ROT: f64 = 37.0;
const KAPPA_VR: f64 = 5.0;
const L_ROT: f64 = 56.0;
const L_VR1: f64 = 37.0;
const L_VR2: f64 = 52.0;
/// The H2O continuum coefficients, in m²/kg (Williams 2025, Table 1, Eq. 6).
const KAPPA_CNT1: f64 = 0.004;
const KAPPA_CNT2: f64 = 0.0002;
/// The CO2 coefficient in m²/kg, the band center and the decay length in
/// cm⁻¹ (Williams 2025, Table 1 and Eq. 5).
const KAPPA_CO2: f64 = 110.0;
const NU_CO2: f64 = 667.0;
const L_CO2: f64 = 12.0;

/// The number of bands of the longwave.
pub const LW_BANDS: usize = 16;
/// The edges of the bands, in cm⁻¹. Own choice, tested on the Earth column
/// against 400 equal bands: narrow bands in the 15 µm CO2 band, so that its
/// wings give the forcing of CO2, and wide ones elsewhere. The midpoint rule
/// on them is within 2–3 W/m² of 400 wavenumbers for the OLR and the surface
/// flux, and within 0.2 W/m² for the doubling of CO2.
pub const LW_EDGES: [f64; LW_BANDS + 1] = [
    10.0, 150.0, 300.0, 420.0, 520.0, 570.0, 620.0, 660.0, 700.0, 750.0, 850.0, 1000.0, 1150.0,
    1300.0, 1500.0, 1900.0, 2500.0,
];

/// The constants of the Planck function per cm⁻¹ (CODATA 2018):
/// `π B_ν = C1 ν³ / (exp(C2 ν / T) − 1)` in W/m² per cm⁻¹, with `ν` in cm⁻¹,
/// `C1 = 2 π h c²` (1e8 for the units) and `C2 = h c / k` in cm K.
const PLANCK_C1: f64 = 3.741_771_852e-8;
const PLANCK_C2: f64 = 1.438_776_877;

/// The Planck source of a band at its middle times its width, `π B_ν(T) Δν`.
fn planck_band(band: usize, t: f64) -> f64 {
    let nu = 0.5 * (LW_EDGES[band] + LW_EDGES[band + 1]);
    let width = LW_EDGES[band + 1] - LW_EDGES[band];
    PLANCK_C1 * nu * nu * nu / (PLANCK_C2 * nu / t).exp_m1() * width
}

/// The absorption coefficients of a band at its middle at the reference state,
/// in m²/kg: the H2O lines, the continuum, and CO2 (Williams 2025, Eqs. 4–6).
fn band_kappa(band: usize) -> [f64; 3] {
    let nu = 0.5 * (LW_EDGES[band] + LW_EDGES[band + 1]);
    let line = if nu < 200.0 {
        KAPPA_ROT
    } else if nu < 1000.0 {
        KAPPA_ROT * (-(nu - 200.0) / L_ROT).exp()
    } else if nu < 1450.0 {
        KAPPA_VR * (-(1450.0 - nu) / L_VR1).exp()
    } else if nu < 1700.0 {
        KAPPA_VR
    } else {
        KAPPA_VR * (-(nu - 1700.0) / L_VR2).exp()
    };
    let continuum = if nu < 1700.0 { KAPPA_CNT1 } else { KAPPA_CNT2 };
    let co2 = if (500.0..=850.0).contains(&nu) {
        KAPPA_CO2 * (-(nu - NU_CO2).abs() / L_CO2).exp()
    } else {
        0.0
    };
    [line, continuum, co2]
}

/// The flux optical depth `τ` at the half levels of the gray scheme of
/// Frierson et al. (2006, Eq. 4), from the top, in `tau` (`L + 1` values).
/// `dry` is the dry optical depth at the reference pressure:
///
/// ```text
/// τ(σ) = f_l σ + (1 − f_l) σ⁴   times  diffusivity (p_s / p_0)^n dry
/// ```
pub fn gray_optical_depth(phys: &Physics, f_l: f64, dry: f64, p_half: &[f64], tau: &mut [f64]) {
    let l = p_half.len() - 1;
    let ps = p_half[l];
    let factor = phys.diffusivity * (ps / phys.p0).powf(phys.pressure_exponent);
    let dry_part = factor * dry.max(0.0);
    tau[0] = 0.0;
    for k in 0..l {
        let sigma = p_half[k + 1] / ps;
        tau[k + 1] = dry_part * (f_l * sigma + (1.0 - f_l) * sigma.powi(4));
    }
}

/// The result of the longwave solve, in W/m².
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LongwaveOut {
    pub olr: f64,
    pub down_surface: f64,
    pub up_surface: f64,
}

/// The work space of [`longwave`] for a column of `L` levels. Nothing in it
/// is an input or an output.
#[derive(Clone, Debug)]
pub struct LwBuf {
    /// The optical depth at the half levels of a band (`L + 1`).
    pub tau: Vec<f64>,
    /// The cloud optical depth of each layer.
    pub tau_cl: Vec<f64>,
    /// The Planck source of each layer and of the ground (`L + 1`) in the
    /// band of the solve.
    pub source: Vec<f64>,
    /// The Planck source of each band at each level and the ground
    /// (`(L + 1) LW_BANDS`), its factor and the share added to the last band,
    /// so that the sum over the bands is `σT⁴`.
    pub planck: Vec<f64>,
    pub scale: Vec<f64>,
    pub extra: Vec<f64>,
    /// `B_1 − B_0` of each layer (`L + 1`).
    pub bint: Vec<f64>,
    /// The fluxes of one band (`L + 1`).
    pub up: Vec<f64>,
    pub down: Vec<f64>,
    /// The mass of each layer in m²/kg times the diffusivity, with the
    /// factors of the lines, the continuum and CO2 (`L` each).
    pub w_line: Vec<f64>,
    pub w_cnt: Vec<f64>,
    pub w_co2: Vec<f64>,
}

impl LwBuf {
    pub fn new(levels: usize) -> LwBuf {
        let v = |n: usize| vec![0.0; n];
        LwBuf {
            tau: v(levels + 1),
            tau_cl: v(levels),
            source: v(levels + 1),
            planck: v((levels + 1) * LW_BANDS),
            scale: v(levels + 1),
            extra: v(levels + 1),
            bint: v(levels + 1),
            up: v(levels + 1),
            down: v(levels + 1),
            w_line: v(levels),
            w_cnt: v(levels),
            w_co2: v(levels),
        }
    }
}

/// The longwave, in two-stream form without scattering (Williams 2025, Eqs.
/// 1–2): the Simple Spectral Model on [`LW_BANDS`] bands. In each band the
/// optical depth of a layer of the pressure `p` and the thickness `δp` is
///
/// ```text
/// Δτ = D δp / g [ (p / p_ref)(κ_line q + κ_CO2 q_CO2)
///                 + κ_cnt q (p_v / p_v,ref) exp(0.02 (T_ref − T)) ]
/// ```
///
/// with `κ` at the middle of the band (Williams 2025, Eqs. 3–9). `q < 0` is
/// taken as 0. The source of a band is `π B_ν(T) Δν` at its middle. The sum
/// over the bands is short of `σT⁴` by the part of the spectrum outside
/// 10–2500 cm⁻¹ and the error of the midpoint rule (0.4 % at 250 K, 1 % at
/// 320 K), and the shortfall is added to the source of the last band, the
/// one next to the part outside. Where the sum is above `σT⁴` (0.01 % at
/// 200 K), all sources are scaled down. So the layers and the ground emit
/// `σT⁴` in all bands together. The ground has the emissivity 1 and
/// `surface_t4` is its `T⁴`.
///
/// With the gray profile (`gray_profile`, Frierson et al. 2006) there is one
/// band with the optical depth of [`gray_optical_depth`] and the source `σT⁴`.
///
/// In each band, the solve uses the exact transmissivity of each layer and a
/// Planck source that is linear in `τ` across the layer. The mean of the
/// source over a layer is the `B` of its level, and its slope is the slope of
/// `B` between the middles of the layers in `τ`, limited by the monotonized
/// central limiter (one-sided at the top and the ground). The source term of
/// the layer is `B_1 − B_0 t − (B_1 − B_0)(1 − t)/Δτ` going down and the
/// mirror image going up, with `B_0` and `B_1` the source at its top and its
/// bottom. A thin layer thus emits `2 Δτ B` of its own temperature, and a
/// layer cannot cool far below the skin temperature. `cloud` is the cloud
/// fraction of each layer; a cloudy layer has
/// `t = (1 − c) e^{−Δτ} + c e^{−Δτ − τ_cl}` in each band, with the `τ_cl` of
/// [`cloud_depths`], and `Δτ = −ln t`.
///
/// `dry` is the dry optical depth of the gray profile. `heating` gets the
/// tendency of `T` in K/s. `up` and `down` (`L + 1`) get the fluxes summed
/// over the bands; the net upward flux is `up − down`.
pub fn longwave(
    phys: &Physics,
    dry: f64,
    p_half: &[f64],
    q: &[f64],
    cloud: &[f64],
    t: &[f64],
    surface_t4: f64,
    buf: &mut LwBuf,
    up: &mut [f64],
    down: &mut [f64],
    heating: &mut [f64],
) -> LongwaveOut {
    let l = t.len();
    cloud_depths(phys, p_half, cloud, &mut buf.tau_cl);
    up[..=l].iter_mut().for_each(|x| *x = 0.0);
    down[..=l].iter_mut().for_each(|x| *x = 0.0);
    if let Some(f_l) = phys.gray_profile {
        gray_optical_depth(phys, f_l, dry, p_half, &mut buf.tau);
        for k in 0..l {
            buf.source[k] = SIGMA * t[k].powi(4);
        }
        buf.source[l] = SIGMA * surface_t4;
        solve_band(cloud, buf);
        up[..=l].copy_from_slice(&buf.up[..=l]);
        down[..=l].copy_from_slice(&buf.down[..=l]);
    } else {
        let ts = surface_t4.sqrt().sqrt();
        let co2 = phys.co2_ppm.max(0.0) * SSM_CO2_MASS;
        for k in 0..l {
            let dp = p_half[k + 1] - p_half[k];
            let p = 0.5 * (p_half[k] + p_half[k + 1]);
            let qk = q[k].max(0.0);
            let mass = SSM_DIFFUSIVITY * dp / phys.g;
            let p_v = qk * p / (0.622 + 0.378 * qk);
            let scale = p / SSM_P_REF;
            buf.w_line[k] = mass * scale * qk;
            buf.w_co2[k] = mass * scale * co2;
            buf.w_cnt[k] =
                mass * qk * (p_v / SSM_PV_REF) * (SSM_CONTINUUM_SIGMA * (SSM_T_REF - t[k])).exp();
        }
        for k in 0..=l {
            let tk = if k < l { t[k] } else { ts };
            let mut sum = 0.0;
            for band in 0..LW_BANDS {
                let b = planck_band(band, tk);
                buf.planck[k * LW_BANDS + band] = b;
                sum += b;
            }
            let total = SIGMA * tk.powi(4);
            buf.scale[k] = if sum > total { total / sum } else { 1.0 };
            buf.extra[k] = (total - sum).max(0.0);
        }
        for band in 0..LW_BANDS {
            let [k_line, k_cnt, k_co2] = band_kappa(band);
            buf.tau[0] = 0.0;
            for k in 0..l {
                let dtau = k_line * buf.w_line[k] + k_cnt * buf.w_cnt[k] + k_co2 * buf.w_co2[k];
                buf.tau[k + 1] = buf.tau[k] + dtau;
            }
            for k in 0..=l {
                let mut s = buf.planck[k * LW_BANDS + band] * buf.scale[k];
                if band == LW_BANDS - 1 {
                    s += buf.extra[k];
                }
                buf.source[k] = s;
            }
            solve_band(cloud, buf);
            for k in 0..=l {
                up[k] += buf.up[k];
                down[k] += buf.down[k];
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

/// The fluxes of one band, from `buf.tau`, `buf.tau_cl` and the Planck
/// source `buf.source` of the layers and of the ground, into `buf.up` and
/// `buf.down`.
fn solve_band(cloud: &[f64], buf: &mut LwBuf) {
    let LwBuf {
        tau,
        tau_cl,
        source: b,
        bint,
        up,
        down,
        ..
    } = buf;
    let l = cloud.len();
    let mid = |k: usize| 0.5 * (tau[k] + tau[k + 1]);
    let slope = |k0: usize, k1: usize| {
        let span = mid(k1) - mid(k0);
        if span > 1e-12 {
            (b[k1] - b[k0]) / span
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
        // A NaN passes through, so that the run fails where the check is.
        let (lo, hi) = (-2.0 * b[k], 2.0 * b[k]);
        bint[k] = if d > hi {
            hi
        } else if d < lo {
            lo
        } else {
            d
        };
    }
    bint[l] = 0.0;
    let edges = |k: usize| (b[k] - 0.5 * bint[k], b[k] + 0.5 * bint[k]);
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
    up[l] = b[l];
    for k in (0..l).rev() {
        let (trans, phi) = layer(k);
        let (b0, b1) = edges(k);
        up[k] = (up[k + 1] * trans + b0 - b1 * trans + (b1 - b0) * phi).max(0.0);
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
/// Visible band: the ozone absorbs. Infrared band: the water vapor absorbs.
/// Both use Lacis and Hansen (1974): the absorbed share `A(x)` of the flux at
/// the top for the path `x` along the slant, `M` times the path above a level
/// for the direct beam. The beam that the air reflects goes up through the
/// path from its reflector: `M u_r + 1.9 (u_r − u)` for ozone and
/// `M y_r + 1.66 (y_r − y)` for water (TM 83901, Sect. 2.3 and the listing of
/// its code). The reflectors are the cloud top, for the cloud reflection,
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
    for b in 0..BANDS {
        let s = insolation[b];
        let rc = (phys.r_cloud[b] * cover).min(1.0);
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
