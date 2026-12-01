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

/// The drag coefficient of the surface layer for the bulk Richardson number
/// `ri` of the lowest level: `κ² / ln²(z_a / z_0)` for `ri ≤ 0`, times
/// `(1 − ri / Ri_c)²` for `0 < ri < Ri_c`, and 0 above `Ri_c` (Frierson et
/// al. 2006). The same coefficient serves momentum, heat, and water, with
/// `z_0h = z_0`.
pub fn drag_coefficient(phys: &Physics, z_a: f64, z0: f64, ri: f64) -> f64 {
    let neutral = (phys.kappa_vk / (z_a / z0).max(1.0 + 1e-6).ln()).powi(2);
    if ri <= 0.0 {
        neutral
    } else if ri < phys.ri_c {
        neutral * (1.0 - ri / phys.ri_c).powi(2)
    } else {
        0.0
    }
}

/// `a2` of the turbulent orographic form drag, from the standard deviation
/// `sd` of the filtered terrain, in m (ECMWF Tech. Memo. 419, Eq. 2).
pub fn tofd_amplitude(sd: f64) -> f64 {
    // n1, n2: the slopes of the spectrum; I_H, k_flt, k_1 in 1/m.
    let (n1, n2, i_h, k_flt, k1) = (-1.9, -2.8, 0.00102, 0.00035, 0.003_f64);
    let a1 = sd * sd / (i_h * f64::powf(k_flt, n1));
    a1 * k1.powf(n1 - n2)
}

/// The acceleration of the turbulent orographic form drag per unit of wind
/// speed and per unit of speed at the height `z`, in 1/m: Eq. 3 of ECMWF
/// Tech. Memo. 419, `α β C_md C_corr 2.109 exp(−(z/1500)^1.5) a2 z^−1.2`. The
/// acceleration is this times `|V| V`. The reading of the constant 2.109 is
/// from a PDF without the decimal points; check it against Beljaars et al.
/// (2004), Eq. 16.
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
    /// The standard deviation of the terrain in the column, in m.
    pub oro_sd: f64,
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

    // The surface layer.
    let z_a = z_full(scratch, b).max(1.0);
    let speed_a = (u[b] * u[b] + v[b] * v[b]).sqrt().max(phys.gust);
    let rho_a = x.p_full[b] / (R_D * t[b]);
    let s_a = CP * t[b] + scratch.phi[b];
    let mut c_h = [0.0; TILES];
    let mut drag_mean = 0.0;
    for (i, tile) in tiles.iter().enumerate() {
        if tile.share <= 0.0 {
            continue;
        }
        let s_s = CP * tile.t_s + x.phi_s;
        let ri = g * z_a * (s_a - s_s) / (CP * t[b] * speed_a * speed_a);
        let cd = drag_coefficient(phys, z_a, tile.z0, ri);
        c_h[i] = rho_a * cd * speed_a;
        drag_mean += tile.share * cd;
    }
    let u_star = speed_a * drag_mean.sqrt();

    // The height of the boundary layer: the bulk Richardson number from the
    // surface reaches Ri_c.
    let s_sfc: f64 = tiles
        .iter()
        .map(|tl| tl.share * (CP * tl.t_s + x.phi_s))
        .sum();
    let ri_bulk = |s: &Scratch, k: usize| {
        let sp = (u[k] * u[k] + v[k] * v[k]).max(phys.gust * phys.gust);
        g * z_full(s, k) * (CP * t[k] + s.phi[k] - s_sfc) / (CP * t[k] * sp)
    };
    let mut height = z_full(scratch, 0).max(z_a);
    let mut below = ri_bulk(scratch, b);
    if below > phys.ri_c {
        height = z_a;
    } else {
        for k in (0..b).rev() {
            let ri = ri_bulk(scratch, k);
            if ri > phys.ri_c {
                let (z0, z1) = (z_full(scratch, k + 1), z_full(scratch, k));
                height = z0 + (phys.ri_c - below) / (ri - below) * (z1 - z0);
                break;
            }
            below = ri;
        }
    }
    out.z_a = z_a;
    out.height = height;

    // The conductance between the levels, `ρ² g K / Δp`. The height of a half
    // level between `k` and `k + 1` is `scratch.phi_half[k + 1]`.
    for k in 0..b {
        let z = (scratch.phi_half[k + 1] - x.phi_s) / g;
        let kdiff = if z >= height {
            0.0
        } else if z <= phys.f_b * height {
            phys.kappa_vk * u_star * z
        } else {
            let r = (height - z) / ((1.0 - phys.f_b) * height);
            phys.kappa_vk * u_star * phys.f_b * height * r * r
        };
        let tm = 0.5 * (t[k] + t[k + 1]);
        let rho = x.p_half[k + 1] / (R_D * tm);
        scratch.cond[k] = rho * rho * g * kdiff / (x.p_full[k + 1] - x.p_full[k]);
    }

    // The orographic form drag, per unit of speed of the level.
    let a2 = tofd_amplitude(x.oro_sd);
    for k in 0..l {
        let speed = (u[k] * u[k] + v[k] * v[k]).sqrt();
        scratch.drag[k] = if x.oro_sd > 0.0 {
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
    let drag_sfc: f64 = (0..TILES).map(|i| tiles[i].share * c_h[i]).sum();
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
        flux.stress = [ch * new_bottom[2], ch * new_bottom[3]];
        flux.exchange = ch;
        stress[0] += w * flux.stress[0];
        stress[1] += w * flux.stress[1];
        out.lw_correction += w * 4.0 * SIGMA * tile.t_s.powi(3) * dtemp;
        tile.t_s += dtemp;
    }
    out.stress = stress;
    for k in 0..l {
        out.oro_stress[0] += mass(k) * scratch.drag[k] * u[k];
        out.oro_stress[1] += mass(k) * scratch.drag[k] * v[k];
    }
    out
}
