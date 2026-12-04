//! The boundary layer and the surface fluxes of the tiles (Frierson et al.
//! 2006, section 2c; Troen and Mahrt 1986; Best et al. 2004; Beljaars, Brown,
//! and Wood 2004). PLAN 4.5.
//!
//! The drag of the surface layer and a K-profile give the diffusivity. The
//! diffusion of `u`, `v`, the dry static energy `s = c_p T + Φ`, and `q` is
//! implicit, and the energy balance of each tile is solved in the same sweep:
//! the temperature change of the tile is linear in the new `s` and `q` of the
//! lowest level, so the two enter the lowest row as a 2 × 2 system. The
//! fluxes are in flux form, so `s`, `q`, and the momentum of the column
//! change exactly by the surface fluxes.

use super::{CP, Physics, R_D, SIGMA, Scratch, TILES, Tile};
use crate::model::saturation;

/// The constants `b` and `d` of the stable functions of the surface layer
/// (Viterbo et al. 1999; ECMWF IFS documentation CY25r1, Part IV, Eqs. 3.32
/// and 3.33).
pub const STABLE_B: f64 = 5.0;
pub const STABLE_D: f64 = 1.0;

/// The drag coefficients of the surface layer for momentum and for heat and
/// water, for the bulk Richardson number `ri` of the lowest level:
/// `κ² / ln²(z_a / z_0)` for `ri ≤ 0` (Frierson et al. 2006), times the
/// stable functions of Viterbo et al. (1999) for `ri > 0`:
/// `1 / (1 + 2 b ri / √(1 + d ri))` for momentum and
/// `1 / (1 + 2 b ri √(1 + d ri))` for heat, with `z_0h = z_0`.
pub fn drag_coefficients(phys: &Physics, z_a: f64, z0: f64, ri: f64) -> [f64; 2] {
    let neutral = (phys.kappa_vk / (z_a / z0).max(1.0 + 1e-6).ln()).powi(2);
    if ri <= 0.0 {
        return [neutral; 2];
    }
    let root = (1.0 + STABLE_D * ri).sqrt();
    [
        neutral / (1.0 + 2.0 * STABLE_B * ri / root),
        neutral / (1.0 + 2.0 * STABLE_B * ri * root),
    ]
}

/// The constants of the terrain spectrum of Beljaars, Brown, and Wood (2004;
/// ECMWF Tech. Memo. 419): `F(k) = a1 k^n1` for `k_0 < k < k_1`, and
/// `a1 k_1^(n1 − n2) k^n2` above, with `k = 2π/λ` in 1/m. `I_H` and `k_flt`
/// give the variance of the filtered terrain, `σ_flt² = a1 I_H k_flt^n1`.
pub const TOFD_N1: f64 = -1.9;
pub const TOFD_N2: f64 = -2.8;
pub const TOFD_K0: f64 = 0.000628;
pub const TOFD_K1: f64 = 0.003;
pub const TOFD_K_FLT: f64 = 0.00035;
pub const TOFD_I_H: f64 = 0.00102;

/// The variance of the filtered terrain `σ_flt²` for the amplitude `a1`.
pub fn tofd_filtered_variance(a1: f64) -> f64 {
    a1 * TOFD_I_H * TOFD_K_FLT.powf(TOFD_N1)
}

/// The amplitude `a1` for the standard deviation `sd` of the filtered terrain
/// (Eq. 2: `a1 = σ_flt² / (I_H k_flt^n1)`).
pub fn tofd_a1_from_sd(sd: f64) -> f64 {
    sd * sd / (TOFD_I_H * TOFD_K_FLT.powf(TOFD_N1))
}

/// The integral of `x^a (1 − cos x)` from `x0` to `x1`, by composite
/// Gauss-Legendre panels of at most one radian. For `x0 = 0` the first panel
/// uses `x = x1 u^4`, which smooths the branch point of `x^a` at 0.
fn tofd_phase_integral(x0: f64, x1: f64, a: f64) -> f64 {
    // The nodes and the weights of the 8-point rule on [-1, 1].
    const NODE: [f64; 4] = [
        0.183_434_642_495_649_8,
        0.525_532_409_916_329,
        0.796_666_477_413_626_7,
        0.960_289_856_497_536_3,
    ];
    const WEIGHT: [f64; 4] = [
        0.362_683_783_378_362,
        0.313_706_645_877_887_3,
        0.222_381_034_453_374_5,
        0.101_228_536_290_376_26,
    ];
    let f = |x: f64| x.powf(a) * (1.0 - x.cos());
    let rule = |g: &dyn Fn(f64) -> f64, lo: f64, hi: f64| {
        let (m, h) = (0.5 * (lo + hi), 0.5 * (hi - lo));
        h * (0..4)
            .map(|i| WEIGHT[i] * (g(m + h * NODE[i]) + g(m - h * NODE[i])))
            .sum::<f64>()
    };
    let mut total = 0.0;
    let mut lo = x0;
    if x0 == 0.0 {
        let top = x1.min(1.0);
        let g = |u: f64| 4.0 * top * u.powi(3) * f(top * u.powi(4));
        total += rule(&g, 0.0, 1.0);
        lo = top;
    }
    if x1 > lo {
        let panels = ((x1 - lo).ceil() as usize).max(1);
        let w = (x1 - lo) / panels as f64;
        for p in 0..panels {
            total += rule(&f, lo + w * p as f64, lo + w * (p + 1) as f64);
        }
    }
    total
}

/// The integral from `x0` to infinity of `x^a (1 − cos x)`, for `a < −1`: the
/// panels up to `2π · 100`, the integral of `x^a` above it, and the
/// oscillating part there, which is below `|a| (2π · 100)^(a − 1)`.
fn tofd_phase_tail(x0: f64, a: f64) -> f64 {
    let top = (std::f64::consts::TAU * 100.0).max(x0);
    tofd_phase_integral(x0, top, a) - top.powf(a + 1.0) / (a + 1.0)
}

/// `J = ∫ x^n1 (1 − cos x) dx` from 0 to infinity: the structure function of
/// the pure power law `k^n1` is `2 J Δ^(−1−n1)`. Its closed form is
/// `−Γ(n1 + 1) cos(π (n1 + 1) / 2)`.
pub fn tofd_power_law_integral() -> f64 {
    tofd_phase_tail(0.0, TOFD_N1)
}

/// The structure function of the terrain spectrum with `a1 = 1` at the lag
/// `delta` in m, in m²: `G(Δ) = 2 ∫ F(k) (1 − cos kΔ) dk` over `k` from 0 to
/// infinity. The substitution `x = kΔ` gives
/// `2 Δ^(−1−n1) ∫0^(k1 Δ) x^n1 (1 − cos x) dx
///  + 2 k1^(n1−n2) Δ^(−1−n2) ∫(k1 Δ)^∞ x^n2 (1 − cos x) dx`.
pub fn tofd_structure(delta: f64) -> f64 {
    let x1 = TOFD_K1 * delta;
    let below = tofd_phase_integral(0.0, x1, TOFD_N1);
    let above = tofd_phase_tail(x1, TOFD_N2);
    2.0 * (delta.powf(-1.0 - TOFD_N1) * below
        + TOFD_K1.powf(TOFD_N1 - TOFD_N2) * delta.powf(-1.0 - TOFD_N2) * above)
}

/// The amplitude `a1` of the terrain spectrum from the mean squared height
/// difference `diff2` (m²) of terrain points a lag `delta` (m) apart, with
/// the sea at sea level. Our own construction from the spectrum of Beljaars
/// et al.: for a one-dimensional spectrum `F`, `D(Δ) = <(h(x + Δ) − h(x))²>
/// = 2 ∫ F(k) (1 − cos kΔ) dk = a1 G(Δ)`, so `a1 = D / G`. A difference at
/// one lag does not see the scales much larger than the lag: a regional slope
/// or a coast adds little to it.
pub fn tofd_a1_from_difference(diff2: f64, delta: f64) -> f64 {
    let g = tofd_structure(delta);
    if g > 0.0 { diff2.max(0.0) / g } else { 0.0 }
}

/// `a2 = a1 k_1^(n1 − n2)` of the turbulent orographic form drag.
pub fn tofd_amplitude(a1: f64) -> f64 {
    a1 * TOFD_K1.powf(TOFD_N1 - TOFD_N2)
}

/// The acceleration of the turbulent orographic form drag per unit of wind
/// speed and per unit of speed at the height `z`, in 1/m: Eq. 3 of ECMWF
/// Tech. Memo. 419, `α β C_md C_corr 2.109 exp(−(z/1500)^1.5) a2 z^−1.2`. The
/// acceleration is this times `|V| V`.
pub fn tofd_coefficient(phys: &Physics, a2: f64, z: f64) -> f64 {
    let [alpha, beta, c_md, c_corr] = phys.tofd;
    alpha
        * beta
        * c_md
        * c_corr
        * 2.109
        * (-(z / 1500.0).powf(1.5)).exp()
        * a2
        * z.max(1.0).powf(-1.2)
}

/// The diffusivity of the boundary layer at the height `z`, with the friction
/// velocity `u_star`, the Richardson number `ri` of the lowest level, the mean
/// `ln z_0`, and the height `h` of the layer (Frierson et al. 2006, Eqs. 17-20):
///
/// ```text
/// K_b(z) = κ u* z / [1 + (Ri/Ri_c) ln(z/z_0) / (1 − Ri/Ri_c)]    (Ri > 0, else the numerator)
/// K = K_b(z)                                             z ≤ f_b h
/// K = K_b(f_b h) (z/(f_b h)) [1 − (z − f_b h)/((1 − f_b) h)]²    f_b h < z < h
/// ```
///
/// `K` is 0 at and above `h`, and where `ri ≥ Ri_c`.
pub fn diffusivity(phys: &Physics, u_star: f64, ri: f64, ln_z0: f64, h: f64, z: f64) -> f64 {
    let k_b = |z: f64| {
        let neutral = phys.kappa_vk * u_star * z;
        if ri <= 0.0 {
            neutral
        } else if ri >= phys.ri_c {
            0.0
        } else {
            let x = ri / phys.ri_c;
            neutral / (1.0 + x * (z.ln() - ln_z0).max(0.0) / (1.0 - x))
        }
    };
    if z >= h {
        0.0
    } else if z <= phys.f_b * h {
        k_b(z)
    } else {
        let zb = phys.f_b * h;
        let r = 1.0 - (z - zb) / ((1.0 - phys.f_b) * h);
        k_b(zb) * (z / zb) * r * r
    }
}

/// The asymptotic length of the free-atmosphere diffusion, in m (Holtslag and
/// Boville 1993, as in CCM3).
pub const FREE_LENGTH: f64 = 30.0;

/// The stability function of the free-atmosphere diffusion for the gradient
/// Richardson number `ri` (Holtslag and Boville 1993, Eq. 3.5):
/// `1 / (1 + 10 Ri (1 + 8 Ri))` for `Ri > 0`, else `sqrt(1 − 18 Ri)`.
pub fn free_stability(ri: f64) -> f64 {
    if ri > 0.0 {
        1.0 / (1.0 + 10.0 * ri * (1.0 + 8.0 * ri))
    } else {
        (1.0 - 18.0 * ri).sqrt()
    }
}

/// The von Kármán constant of the mixing length.
pub const FREE_KARMAN: f64 = 0.4;

/// The mixing length at the height `z` above the ground, in m:
/// `1/l = 1/(κ z) + 1/λ` (Holtslag and Boville 1993).
pub fn free_length(z: f64) -> f64 {
    let kz = FREE_KARMAN * z.max(0.0);
    kz * FREE_LENGTH / (kz + FREE_LENGTH)
}

/// The diffusivity of the free atmosphere at an interface at the height `z`
/// above the ground, `K = l² |S| F(Ri)`, from the squared shear `shear2` and
/// the squared buoyancy frequency `n2`.
pub fn free_diffusivity(shear2: f64, n2: f64, z: f64) -> f64 {
    let l = free_length(z);
    let l2 = l * l;
    if n2 <= 0.0 {
        // |S| sqrt(1 − 18 N²/S²) without the division.
        l2 * (shear2 - 18.0 * n2).sqrt()
    } else {
        let s2 = shear2.max(1e-12);
        l2 * s2.sqrt() * free_stability(n2 / s2)
    }
}

/// The input of the solve.
pub struct BoundaryIn<'a> {
    pub p_half: &'a [f64],
    pub p_full: &'a [f64],
    /// The geopotential of the ground, in m²/s².
    pub phi_s: f64,
    /// The downward longwave at the ground, in W/m².
    pub lw_down: f64,
    /// The shortwave that each tile absorbs, in W/m².
    pub sw_absorbed: [f64; TILES],
    /// The amplitude `a1` of the terrain spectrum of the column
    /// ([`tofd_a1_from_difference`]).
    pub oro_a1: f64,
    pub dt: f64,
}

/// The fluxes of one tile for the step, per m² of the tile.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TileFlux {
    /// The sensible heat from the surface to the air, in W/m².
    pub sensible: f64,
    /// The latent heat from the surface to the air, in W/m².
    pub latent: f64,
    /// The evaporation, in kg/(m² s).
    pub evaporation: f64,
    /// The net longwave into the surface, in W/m².
    pub lw_net: f64,
    /// The conduction from below into the surface, in W/m².
    pub conduction: f64,
    /// The stress of the air on the surface, in N/m².
    pub stress: [f64; 2],
    /// The exchange `ρ C |V|` of the tile, in kg/(m² s).
    pub exchange: f64,
    /// The change of the surface temperature, in K.
    pub delta_t: f64,
}

/// The result of the solve.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoundaryOut {
    pub tiles: [TileFlux; TILES],
    /// The stress of the air on the surface, the mean of the tiles, in N/m².
    pub stress: [f64; 2],
    /// The stress of the turbulent orographic form drag, in N/m².
    pub oro_stress: [f64; 2],
    /// The height of the lowest level, in m, and the height of the boundary
    /// layer.
    pub z_a: f64,
    pub height: f64,
    /// The mean of `4 σ T³ ΔT` of the tiles, in W/m²: the change of the
    /// upward longwave that the radiation of this step did not see.
    pub lw_correction: f64,
    /// The kinetic energy that the surface stress, the form drag, and the
    /// diffusion of momentum remove, in W/m². It returns as heat to the
    /// levels that lose kinetic energy.
    pub ke_heating: f64,
}

/// Solves the diffusion of the column and the energy balance of the tiles.
/// `t`, `q`, `u`, `v` are the values at the start and are replaced by the new
/// ones. `scratch.phi` and `scratch.phi_half` hold the geopotential of the
/// column. Updates `t_s` of the tiles.
pub fn solve(
    phys: &Physics,
    x: &BoundaryIn,
    t: &mut [f64],
    q: &mut [f64],
    u: &mut [f64],
    v: &mut [f64],
    tiles: &mut [Tile; TILES],
    scratch: &mut Scratch,
) -> BoundaryOut {
    let l = t.len();
    let b = l - 1;
    let g = phys.g;
    let p_s = x.p_half[l];
    let mass = |k: usize| (x.p_half[k + 1] - x.p_half[k]) / g;
    let z_full = |s: &Scratch, k: usize| (s.phi[k] - x.phi_s) / g;
    let mut out = BoundaryOut::default();
    scratch.wind0[0].copy_from_slice(u);
    scratch.wind0[1].copy_from_slice(v);

    // The surface layer.
    let z_a = z_full(scratch, b).max(1.0);
    let speed_a = (u[b] * u[b] + v[b] * v[b]).sqrt().max(phys.gust);
    let rho_a = x.p_full[b] / (R_D * t[b]);
    let s_a = CP * t[b] + scratch.phi[b];
    let mut c_h = [0.0; TILES];
    let mut c_m = [0.0; TILES];
    let (mut drag_mean, mut ri_mean, mut ln_z0) = (0.0, 0.0, 0.0);
    for (i, tile) in tiles.iter().enumerate() {
        if tile.share <= 0.0 {
            continue;
        }
        let s_s = CP * tile.t_s + x.phi_s;
        let ri = g * z_a * (s_a - s_s) / (CP * t[b] * speed_a * speed_a);
        let [cm, ch] = drag_coefficients(phys, z_a, tile.z0, ri);
        c_h[i] = rho_a * ch * speed_a;
        c_m[i] = rho_a * cm * speed_a;
        drag_mean += tile.share * cm;
        ri_mean += tile.share * ri;
        ln_z0 += tile.share * tile.z0.ln();
    }
    let u_star = speed_a * drag_mean.sqrt();

    // The height of the boundary layer: the lowest level where the bulk
    // Richardson number, from the virtual dry static energy of the lowest
    // level, reaches Ri_c (Frierson et al. 2006, Eq. 16).
    let s_v = |s: &Scratch, k: usize| CP * t[k] * (1.0 + 0.608 * q[k]) + s.phi[k];
    let s_v_a = s_v(scratch, b);
    let ri_bulk = |s: &Scratch, k: usize| {
        let sp = (u[k] * u[k] + v[k] * v[k]).max(phys.gust * phys.gust);
        let dz = z_full(s, k) - z_a;
        g * dz * (s_v(s, k) - s_v_a) / (CP * t[b] * sp)
    };
    let mut height = z_full(scratch, 0).max(z_a);
    let mut below = 0.0;
    let mut below_z = z_a;
    for k in (0..b).rev() {
        let ri = ri_bulk(scratch, k);
        if ri > phys.ri_c {
            let z1 = z_full(scratch, k);
            height = below_z + (phys.ri_c - below) / (ri - below) * (z1 - below_z);
            break;
        }
        below = ri;
        below_z = z_full(scratch, k);
    }
    out.z_a = z_a;
    out.height = height;

    // The conductance between the levels, `ρ² g K / Δp`. The height of a half
    // level between `k` and `k + 1` is `scratch.phi_half[k + 1]`.
    for k in 0..b {
        let z = (scratch.phi_half[k + 1] - x.phi_s) / g;
        let mut kdiff = diffusivity(phys, u_star, ri_mean, ln_z0, height, z);
        {
            // The free atmosphere, from the shear and the virtual dry static
            // energy between the two levels. The larger of the two
            // diffusivities applies (CCM3).
            let dz = ((scratch.phi[k] - scratch.phi[k + 1]) / g).max(1.0);
            let (du, dv) = (u[k] - u[k + 1], v[k] - v[k + 1]);
            let tv = 0.5 * (t[k] * (1.0 + 0.608 * q[k]) + t[k + 1] * (1.0 + 0.608 * q[k + 1]));
            let ds = s_v(scratch, k) - s_v(scratch, k + 1);
            let n2 = g * ds / (CP * tv * dz);
            kdiff = kdiff.max(free_diffusivity((du * du + dv * dv) / (dz * dz), n2, z));
        }
        let tm = 0.5 * (t[k] + t[k + 1]);
        let rho = x.p_half[k + 1] / (R_D * tm);
        scratch.cond[k] = rho * rho * g * kdiff / (x.p_full[k + 1] - x.p_full[k]);
    }

    // The orographic form drag, per unit of speed of the level.
    let a2 = tofd_amplitude(x.oro_a1);
    for k in 0..l {
        let speed = (u[k] * u[k] + v[k] * v[k]).sqrt();
        scratch.drag[k] = if x.oro_a1 > 0.0 {
            tofd_coefficient(phys, a2, z_full(scratch, k)) * speed
        } else {
            0.0
        };
    }

    // The tiles: ΔT = a + b s_n + d q_n.
    let (mut hs0, mut hss, mut hsq, mut hq0, mut hqs, mut hqq) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut lin = [(0.0, 0.0, 0.0, 0.0, 0.0); TILES]; // a, b, d, q_sat, dq_sat
    for (i, tile) in tiles.iter().enumerate() {
        let w = tile.share;
        if w <= 0.0 {
            continue;
        }
        let (qsat, dqsat) = saturation(tile.t_s, p_s);
        let s_s = CP * tile.t_s + x.phi_s;
        let ch = c_h[i];
        let cq = ch * tile.wetness;
        let a_i = x.sw_absorbed[i] + x.lw_down - SIGMA * tile.t_s.powi(4)
            + tile.conductance * (tile.t_deep - tile.t_s);
        let b_i = 4.0 * SIGMA * tile.t_s.powi(3) + tile.conductance;
        let den = tile.capacity / x.dt + b_i + ch * CP + phys.lv * cq * dqsat;
        let (a, bs, dq) = (
            (a_i - ch * s_s - phys.lv * cq * qsat) / den,
            ch / den,
            phys.lv * cq / den,
        );
        lin[i] = (a, bs, dq, qsat, dqsat);
        hs0 += w * ch * (s_s + CP * a);
        hss += w * ch * (1.0 - CP * bs);
        hsq += w * ch * CP * dq;
        hq0 += w * cq * (qsat + dqsat * a);
        hqs += w * cq * dqsat * bs;
        hqq += w * cq * (1.0 - dqsat * dq);
    }

    // The elimination from the top, x_k = e_k + f_k x_{k+1}, for s, q, u, v.
    // `scratch.elim[n]` holds e and `scratch.elim[4 + n]` holds f.
    let dt = x.dt;
    let s_old = |s: &Scratch, k: usize| CP * t[k] + s.phi[k];
    for k in 0..b {
        let m = mass(k);
        let up = scratch.cond[k];
        let down = if k > 0 { scratch.cond[k - 1] } else { 0.0 };
        for n in 0..4 {
            let old = match n {
                0 => s_old(scratch, k),
                1 => q[k],
                2 => u[k],
                _ => v[k],
            };
            let sink = if n >= 2 { m * scratch.drag[k] } else { 0.0 };
            let (e_prev, f_prev) = if k > 0 {
                (scratch.elim[n][k - 1], scratch.elim[4 + n][k - 1])
            } else {
                (0.0, 0.0)
            };
            let den = m / dt + up + down * (1.0 - f_prev) + sink;
            scratch.elim[n][k] = (m / dt * old + down * e_prev) / den;
            scratch.elim[4 + n][k] = up / den;
        }
    }

    // The lowest level: s and q with the tiles as a 2 x 2 system, and the
    // momentum with the drag of the surface.
    let c_b = scratch.cond[b - 1];
    let m = mass(b);
    let (e_s, f_s) = (scratch.elim[0][b - 1], scratch.elim[4][b - 1]);
    let (e_q, f_q) = (scratch.elim[1][b - 1], scratch.elim[5][b - 1]);
    let a11 = m / dt + hss + c_b * (1.0 - f_s);
    let a12 = -hsq;
    let r1 = m / dt * s_old(scratch, b) + hs0 + c_b * e_s;
    let a21 = -hqs;
    let a22 = m / dt + hqq + c_b * (1.0 - f_q);
    let r2 = m / dt * q[b] + hq0 + c_b * e_q;
    let det = a11 * a22 - a12 * a21;
    let mut xs = [0.0; 4];
    xs[0] = (r1 * a22 - a12 * r2) / det;
    xs[1] = (a11 * r2 - a21 * r1) / det;
    let drag_sfc: f64 = (0..TILES).map(|i| tiles[i].share * c_m[i]).sum();
    for n in 2..4 {
        let old = if n == 2 { u[b] } else { v[b] };
        let (e_n, f_n) = (scratch.elim[n][b - 1], scratch.elim[4 + n][b - 1]);
        let den = m / dt + drag_sfc + m * scratch.drag[b] + c_b * (1.0 - f_n);
        xs[n] = (m / dt * old + c_b * e_n) / den;
    }
    let new_bottom = xs;
    t[b] = (xs[0] - scratch.phi[b]) / CP;
    q[b] = xs[1];
    u[b] = xs[2];
    v[b] = xs[3];
    for k in (0..b).rev() {
        for n in 0..4 {
            xs[n] = scratch.elim[n][k] + scratch.elim[4 + n][k] * xs[n];
        }
        t[k] = (xs[0] - scratch.phi[k]) / CP;
        q[k] = xs[1];
        u[k] = xs[2];
        v[k] = xs[3];
    }
    let (s_n, q_n) = (new_bottom[0], new_bottom[1]);

    // The tiles.
    let mut stress = [0.0; 2];
    for (i, tile) in tiles.iter_mut().enumerate() {
        let w = tile.share;
        if w <= 0.0 {
            continue;
        }
        let (a, bs, dq, qsat, dqsat) = lin[i];
        let dtemp = a + bs * s_n + dq * q_n;
        let ch = c_h[i];
        let cq = ch * tile.wetness;
        let s_s = CP * tile.t_s + x.phi_s;
        let evaporation = cq * (qsat + dqsat * dtemp - q_n);
        let flux = &mut out.tiles[i];
        flux.delta_t = dtemp;
        flux.sensible = ch * (s_s + CP * dtemp - s_n);
        flux.evaporation = evaporation;
        flux.latent = phys.lv * evaporation;
        flux.lw_net = x.lw_down - SIGMA * tile.t_s.powi(4) - 4.0 * SIGMA * tile.t_s.powi(3) * dtemp;
        flux.conduction = tile.conductance * (tile.t_deep - tile.t_s - dtemp);
        flux.stress = [c_m[i] * new_bottom[2], c_m[i] * new_bottom[3]];
        flux.exchange = ch;
        stress[0] += w * flux.stress[0];
        stress[1] += w * flux.stress[1];
        out.lw_correction += w * 4.0 * SIGMA * tile.t_s.powi(3) * dtemp;
        tile.t_s += dtemp;
    }
    out.stress = stress;
    // The kinetic energy of each level that the friction removes goes back as
    // heat to the levels that lose it, in proportion to their loss.
    let (mut total, mut gross) = (0.0, 0.0);
    for k in 0..l {
        let d = 0.5
            * mass(k)
            * (scratch.wind0[0][k].powi(2) + scratch.wind0[1][k].powi(2)
                - u[k] * u[k]
                - v[k] * v[k])
            / x.dt;
        scratch.dt_conv[k] = d;
        total += d;
        gross += d.max(0.0);
    }
    if total > 0.0 && gross > 0.0 {
        for k in 0..l {
            let heat = scratch.dt_conv[k].max(0.0) * total / gross;
            t[k] += heat * x.dt / (CP * mass(k));
        }
        out.ke_heating = total;
    }
    for k in 0..l {
        out.oro_stress[0] += mass(k) * scratch.drag[k] * u[k];
        out.oro_stress[1] += mass(k) * scratch.drag[k] * v[k];
    }
    out
}
