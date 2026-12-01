//! The column physics of the atmosphere: radiation, convection, large-scale
//! condensation, the boundary layer with the surface fluxes of the tiles,
//! and the clouds. A column is a set of slices over levels, from the top
//! (index 0) to the ground (index `L − 1`). The column code does not depend
//! on the dynamical core.

#![allow(
    clippy::needless_range_loop,
    clippy::too_many_arguments,
    clippy::field_reassign_with_default
)]

pub mod atmosphere;
pub mod boundary;
pub mod clouds;
pub mod column;
pub mod condensation;
pub mod convection;
pub mod radiation;
pub mod spinup;

pub use atmosphere::{
    Atmosphere, Config, Diagnostics, Timers, default_core, max_step, sea_level_pressure,
};
pub use column::{Cache, ColumnIn, ColumnOut, ColumnState, step_column};

/// The gas constant of dry air, in J/(kg K), on all worlds. PLAN 2.1.
pub const R_D: f64 = 287.04;
/// The specific heat of dry air at constant pressure, in J/(kg K). PLAN 2.1.
pub const CP: f64 = 1004.64;
/// `R_D / CP`.
pub const KAPPA: f64 = R_D / CP;
/// The Stefan-Boltzmann constant, in W/(m² K⁴), as in `model.rs`.
pub const SIGMA: f64 = crate::model::SIGMA;
/// The seconds of a day, for the rain rate of the clouds.
pub const DAY_S: f64 = 86_400.0;

/// The number of surface tiles of a core cell: land, open water, sea ice.
pub const TILES: usize = 3;
/// The number of bands of the shortwave: visible and infrared.
pub const BANDS: usize = 2;

/// One surface tile of a column. The tile temperatures start at the block
/// means of the model step and change with the fluxes of the core. The
/// humidity of the surface is the saturation humidity at `t_s` and the
/// surface pressure, times the wetness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    /// The share of the column, 0 to 1. The shares sum to 1.
    pub share: f64,
    /// The temperature of the surface, in K.
    pub t_s: f64,
    /// The wetness `β` of the evaporation: 1 over water and ice.
    pub wetness: f64,
    /// The roughness length, in m.
    pub z0: f64,
    /// The albedo in the visible and the infrared band.
    pub albedo: [f64; BANDS],
    /// The heat capacity of the surface, in J/(m² K). Zero for a floe.
    pub capacity: f64,
    /// The conductance to the deep temperature `t_deep`, in W/(m² K): the
    /// conduction of the ice, 0 for land and open water.
    pub conductance: f64,
    /// The temperature below the surface that the conduction relaxes to, in K.
    pub t_deep: f64,
}

impl Tile {
    /// A tile with no share, for an unused slot.
    pub const EMPTY: Tile = Tile {
        share: 0.0,
        t_s: 288.0,
        wetness: 1.0,
        z0: 1e-3,
        albedo: [0.1, 0.1],
        capacity: 1e6,
        conductance: 0.0,
        t_deep: 288.0,
    };
}

/// The constants of the column physics. Each has its source.
#[derive(Clone, Debug, PartialEq)]
pub struct Physics {
    /// The gravity, in m/s².
    pub g: f64,
    /// The mean sea-level pressure, the reference of the optical depth, in Pa.
    pub p0: f64,
    /// The latent heat of vaporization, in J/kg (`Params::lv`).
    pub lv: f64,

    /// The diffusivity factor of the flux optical depth (tier 1).
    pub diffusivity: f64,
    /// The exponent of the pressure broadening of the optical depth, 2 for
    /// well-mixed gas (Robinson and Catling 2012; tier 1).
    pub pressure_exponent: f64,
    /// The share `f_l` of the dry optical depth that is linear in `σ` and the
    /// exponent `b` of the rest: `τ_dry(σ) ∝ f_l σ + (1 − f_l) σ^b`
    /// (`radiation::dry_profile`). The Earth has `f_l = 1`, `τ_dry ∝ p`: the
    /// `n = 1` of Robinson and Catling (2012) for an opacity that does not
    /// depend on the pressure. With the dry optical depth of tier 1, it gives
    /// the shortest radiative time of the stratosphere of the profiles with
    /// `τ ∝ p^n`, `1 ≤ n ≤ 2`, 56 days at 215 K. Newman and Rosenfield (1997) give a
    /// global mean of 28 days at 100 hPa and 4 days at 1 hPa; Hitchcock et
    /// al. (2013) give up to 70 to 80 days in the Arctic lower stratosphere.
    pub dry_linear: f64,
    pub dry_exponent: f64,
    /// The exponent `m` of the pressure scaling of the water vapor amount of
    /// the shortwave, `w = w' (p / p_r)^m` (Chou and Suarez 1999, Eq. 3.5).
    pub sw_pressure_exponent: f64,
    /// The optical depth of each e-fold of `1 + W / W_ref` (tier 1 `k_h2o`).
    pub k_h2o: f64,
    /// The column water vapor of the e-fold, in kg/m². Tier 1 has
    /// `ln(1 + q / q_ref)` = 2.34 at the Earth humidity; the Earth column of
    /// 25 kg/m² gives the same with `W_ref` = 25 / (exp(2.34) − 1) = 2.7.
    pub w_ref: f64,
    /// The optical depth that a cloud adds: one value for each group of
    /// adjacent cloudy layers, split by mass (`radiation::cloud_depths`).
    /// Placeholder from tier 1 (`cloud_tau`); step 9 tunes it to CERES.
    pub tau_cloud: f64,
    /// The reflection of clear air at the ground (tier 1 `clear_reflectance`)
    /// and of the clouds per unit of cover (tier 1: `(0.264 − 0.107) / 0.6`),
    /// in each band. Step 9 tunes them.
    pub r_clear: [f64; BANDS],
    pub r_cloud: [f64; BANDS],
    /// The absorption of clear air at the Earth column, per `sqrt(W / W_ref)`,
    /// and of the clouds per unit of cover. Placeholders; step 9 tunes them.
    pub a_clear: [f64; BANDS],
    pub a_cloud: [f64; BANDS],

    /// The relative humidity of the reference profile of the convection
    /// (Frierson 2007), and its relaxation time, in s.
    pub rh_sbm: f64,
    pub tau_sbm: f64,

    /// The critical relative humidity of the layer cloud (Slingo 1987).
    pub rh_crit: f64,
    /// The convective cloud `a + b ln P`, with `P` in mm/day, and its
    /// maximum (Slingo 1987).
    pub conv_cloud: [f64; 2],
    pub conv_cloud_max: f64,
    /// The slope and the offset of the stratus on the stability of the lower
    /// troposphere (Klein and Hartmann 1993).
    pub stratus: [f64; 2],
    /// The pressure of the top of the inversion layer, as a share of the
    /// surface pressure (Klein and Hartmann: 700 hPa of 1013 hPa).
    pub stratus_top: f64,
    /// The pressure of the layer of the stratus, as a share of the surface
    /// pressure. Own choice: the boundary-layer top near 850 hPa.
    pub stratus_layer: f64,

    /// The von Kármán constant.
    pub kappa_vk: f64,
    /// The critical bulk Richardson number (Frierson et al. 2006).
    pub ri_c: f64,
    /// The share of the boundary layer with the surface-layer diffusivity
    /// (Frierson et al. 2006).
    pub f_b: f64,
    /// The gust floor of the surface wind, in m/s. PLAN 4.5.
    pub gust: f64,
    /// The constants of the turbulent orographic form drag (Beljaars, Brown,
    /// and Wood 2004; ECMWF Tech. Memo. 419): `α`, `β`, `C_md`, `C_corr`.
    pub tofd: [f64; 4],

    /// Whether the diagnostic clouds act. Off for the aquaplanet of Frierson
    /// et al. (2006).
    pub clouds: bool,
    /// The share `f_l` of the linear term in the vertical profile of the
    /// optical depth of Frierson et al. (2006),
    /// `τ(σ) = τ_s (f_l σ + (1 − f_l) σ⁴)`, instead of the profile of tier 1.
    /// With it, `dry_tau` is the optical depth `τ_s` of the whole column
    /// (times the diffusivity factor) and the water vapor adds none.
    pub gray_profile: Option<f64>,
}

impl Physics {
    /// The Earth, with the constants of tier 1 where it has them.
    pub fn earth() -> Physics {
        Physics {
            g: 9.81,
            p0: 101_325.0,
            lv: 2.5e6,
            diffusivity: 1.66,
            pressure_exponent: 2.0,
            dry_linear: 1.0,
            dry_exponent: 2.0,
            sw_pressure_exponent: 0.8,
            k_h2o: 0.25,
            w_ref: 2.7,
            tau_cloud: 0.59,
            r_clear: [0.107, 0.107],
            r_cloud: [0.262, 0.262],
            a_clear: [0.065, 0.065],
            a_cloud: [0.05, 0.05],
            rh_sbm: 0.7,
            tau_sbm: 7200.0,
            rh_crit: 0.8,
            conv_cloud: [0.245, 0.125],
            conv_cloud_max: 0.8,
            stratus: [0.057, 0.5573],
            stratus_top: 0.7,
            stratus_layer: 0.85,
            kappa_vk: 0.4,
            ri_c: 1.0,
            f_b: 0.1,
            gust: 1.0,
            tofd: [12.0, 1.0, 0.005, 0.6],
            clouds: true,
            gray_profile: None,
        }
    }
}

/// The work arrays of the column code. One per thread; the hot path does not
/// allocate.
#[derive(Clone, Debug)]
pub struct Scratch {
    pub levels: usize,
    /// The geopotential at the levels, and at the half levels (`L + 1`).
    pub phi: Vec<f64>,
    pub phi_half: Vec<f64>,
    /// The optical depth at the half levels (`L + 1`).
    pub tau: Vec<f64>,
    /// The longwave fluxes at the half levels (`L + 1`).
    pub up: Vec<f64>,
    pub down: Vec<f64>,
    /// The reference profiles and the tendencies of the convection.
    pub t_ref: Vec<f64>,
    pub q_ref: Vec<f64>,
    pub dt_conv: Vec<f64>,
    pub dq_conv: Vec<f64>,
    /// The work arrays of the boundary-layer solve.
    pub cond: Vec<f64>,
    pub elim: [Vec<f64>; 8],
    pub drag: Vec<f64>,
    pub height: Vec<f64>,
    /// The wind at the start of the boundary-layer solve.
    pub wind0: [Vec<f64>; 2],
}

impl Scratch {
    pub fn new(levels: usize) -> Scratch {
        let v = |n: usize| vec![0.0; n];
        Scratch {
            levels,
            phi: v(levels),
            phi_half: v(levels + 1),
            tau: v(levels + 1),
            up: v(levels + 1),
            down: v(levels + 1),
            t_ref: v(levels),
            q_ref: v(levels),
            dt_conv: v(levels),
            dq_conv: v(levels),
            cond: v(levels + 1),
            elim: std::array::from_fn(|_| v(levels)),
            drag: v(levels),
            height: v(levels + 1),
            wind0: [v(levels), v(levels)],
        }
    }
}

/// The geopotential of the levels and of the half levels from the
/// temperatures (Simmons and Burridge 1981; PLAN 2.3). The top half level
/// (`p = 0`) has no finite value and gets the value of the first level.
pub fn geopotential(phi_s: f64, p_half: &[f64], t: &[f64], phi: &mut [f64], phi_half: &mut [f64]) {
    let l = t.len();
    phi_half[l] = phi_s;
    for k in (0..l).rev() {
        let dp = p_half[k + 1] - p_half[k];
        if k == 0 {
            phi[0] = phi_half[1] + std::f64::consts::LN_2 * R_D * t[0];
            phi_half[0] = phi[0];
        } else {
            let lambda = (p_half[k + 1] / p_half[k]).ln();
            let alpha = 1.0 - p_half[k] / dp * lambda;
            phi[k] = phi_half[k + 1] + alpha * R_D * t[k];
            phi_half[k] = phi_half[k + 1] + R_D * t[k] * lambda;
        }
    }
}
