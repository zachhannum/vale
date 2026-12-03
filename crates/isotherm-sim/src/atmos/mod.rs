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
    Atmosphere, Config, Diagnostics, Planner, Timers, default_core, max_step, sea_level_pressure,
    tracer_steps,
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
    /// The optical depth of each e-fold of `1 + W / W_ref` (tier 1 `k_h2o`).
    pub k_h2o: f64,
    /// The column water vapor of the e-fold, in kg/m². Tier 1 has
    /// `ln(1 + q / q_ref)` = 2.34 at the Earth humidity; the Earth column of
    /// 25 kg/m² gives the same with `W_ref` = 25 / (exp(2.34) − 1) = 2.7.
    pub w_ref: f64,
    /// Not used by the CPU model, which has `radiation::cloud_depths`. The
    /// GPU step still has the old depth of one cloud (3.5, tuned to the
    /// longwave cloud effect of CERES EBAF).
    pub tau_cloud: f64,
    /// The reflection of clear air in each band. The Earth has the Rayleigh
    /// albedo of Lacis and Hansen (1974, Eq. 41), `0.28 / (1 + 6.43 μ0)` of
    /// the flux of the Sun at `μ0 = 0.5`, all in the visible band (0.0664
    /// over the share 0.488 of the Sun below 0.7 µm), and the reflection of
    /// the aerosols in both bands: 0.016, the clear-sky effect of about
    /// −5.3 W/m² of 340 W/m² (Yu et al. 2006: −5.5 over the sea, −4.9 over
    /// land).
    pub r_clear: [f64; BANDS],
    /// The reflection of the clouds per unit of cover with the gray profile
    /// of Frierson et al. (2006). The model of the Earth gets it from the
    /// cloud water (`radiation::cloud_reflectance`).
    pub r_cloud: [f64; BANDS],
    /// The in-cloud water density at the ground, in g/m³, of the profile of
    /// Kiehl et al. (1998, Eq. 3). CCM3 has 0.21. 0.11 gives the mean
    /// in-cloud water path of ISCCP, 65 g/m² (Rossow and Schiffer 1999).
    pub cloud_water: f64,
    /// The effective radius of the liquid cloud droplets, in µm: 14 µm, as
    /// CAM3 over the sea and near the 14.9 µm of MODIS (King et al. 2013).
    pub cloud_radius: f64,
    /// The reduction of the shortwave optical depth of a cloud that is not
    /// uniform (Cahalan et al. 1994: 0.7).
    pub cloud_inhomogeneity: f64,
    /// The factor of the absorption of ozone in its band of the longwave
    /// (`radiation::OZONE_TERMS`): 1 for the ozone of the Earth, 0 for none.
    pub ozone_lw: f64,
    /// The absorption of clear air at the Earth column, per `sqrt(W / W_ref)`,
    /// and of the clouds per unit of cover. Placeholders; step 9 tunes them.
    pub a_clear: [f64; BANDS],
    pub a_cloud: [f64; BANDS],

    /// The relative humidity of the reference profile of the convection, 0.8
    /// in the range of Frierson (2007), and its relaxation time, in s.
    pub rh_sbm: f64,
    pub tau_sbm: f64,

    /// The critical relative humidity of the layer cloud of Slingo (1987):
    /// 0.9, the value of CCM3 (`RH_min` of `cldfrc`, tuned in CCM3), the
    /// model of the cloud water.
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
            k_h2o: 0.25,
            w_ref: 2.7,
            tau_cloud: 3.5,
            r_clear: [0.152, 0.016],
            r_cloud: [0.28, 0.28],
            cloud_water: 0.11,
            cloud_radius: 14.0,
            cloud_inhomogeneity: 0.7,
            ozone_lw: 1.0,
            a_clear: [0.065, 0.065],
            a_cloud: [0.05, 0.05],
            rh_sbm: 0.8,
            tau_sbm: 7200.0,
            rh_crit: 0.9,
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
    /// The optical depth of the window band, and the work space of the
    /// longwave.
    pub tau_w: Vec<f64>,
    pub lw_work: Vec<f64>,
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
            tau_w: v(levels + 1),
            lw_work: v(radiation::lw_work_len(levels)),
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
