//! All the physics of one column for one core step, in the order of PLAN 4:
//! radiation (every few steps, held between), convection, large-scale
//! condensation, then the boundary layer with the surface fluxes of the
//! tiles.

use super::boundary::{self, BoundaryIn, BoundaryOut};
use super::clouds::{self, CloudIn};
use super::condensation;
use super::convection;
use super::radiation;
use super::{BANDS, Physics, SIGMA, Scratch, TILES, Tile, geopotential};

/// The input of a column that the physics does not change. Levels run from
/// the top (index 0) to the ground.
pub struct ColumnIn<'a> {
    pub phys: &'a Physics,
    /// The pressure of the half levels (`L + 1` values, the first is the top)
    /// and of the levels (`L` values), in Pa. The pressure of a level is the
    /// one that the dynamical core uses for its `q_s` and its heating.
    pub p_half: &'a [f64],
    pub p_full: &'a [f64],
    /// The geopotential of the ground, in m²/s².
    pub phi_s: f64,
    /// The amplitude `a1` of the terrain spectrum of the column
    /// (`boundary::tofd_a1_from_difference`).
    pub oro_a1: f64,
    /// The flux of the star at the top in the visible and the infrared
    /// band, averaged over the day, in W/m².
    pub insolation: [f64; BANDS],
    /// The dry optical depth at the reference pressure of tier 1,
    /// `Params::dry_optical_depth`.
    pub dry_tau: f64,
    /// The length of the step, in s.
    pub dt: f64,
    /// Whether the radiation is computed in this step. It is always computed
    /// when the cache is new.
    pub update_radiation: bool,
}

/// The fields that the physics changes.
pub struct ColumnState<'a> {
    pub t: &'a mut [f64],
    pub q: &'a mut [f64],
    pub u: &'a mut [f64],
    pub v: &'a mut [f64],
    pub tiles: &'a mut [Tile; TILES],
}

/// What the column keeps between steps: the heating rates of the radiation,
/// the clouds, and the last convection.
#[derive(Clone, Debug)]
pub struct Cache {
    pub valid: bool,
    pub lw_heating: Vec<f64>,
    pub sw_heating: Vec<f64>,
    pub cloud: Vec<f64>,
    pub cover: f64,
    pub olr: f64,
    pub lw_down: f64,
    pub lw_up: f64,
    pub sw_air: f64,
    pub sw_down: [f64; BANDS],
    pub reflectance: [f64; BANDS],
    /// The convective rain of the last step, in kg/(m² s), and its levels.
    pub conv_rain: f64,
    pub conv_base: usize,
    pub conv_top: Option<usize>,
    /// The energy that the held longwave left out since the last radiation
    /// update, in J/m² (see `ColumnOut::lw_mismatch`).
    pub lw_mismatch_j: f64,
}

impl Cache {
    pub fn new(levels: usize) -> Cache {
        Cache {
            valid: false,
            lw_heating: vec![0.0; levels],
            sw_heating: vec![0.0; levels],
            cloud: vec![0.0; levels],
            cover: 0.0,
            olr: 0.0,
            lw_down: 0.0,
            lw_up: 0.0,
            sw_air: 0.0,
            sw_down: [0.0; BANDS],
            reflectance: [0.0; BANDS],
            conv_rain: 0.0,
            conv_base: levels - 1,
            conv_top: None,
            lw_mismatch_j: 0.0,
        }
    }
}

/// The diagnostics and the fluxes of a step, for the coupling (PLAN 5.2).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColumnOut {
    /// The rain of the convection and of the large-scale condensation, in
    /// kg/(m² s).
    pub precip_convective: f64,
    pub precip_large_scale: f64,
    /// The outgoing longwave, the downward longwave at the ground, and the
    /// shortwave that the air absorbs, in W/m².
    pub olr: f64,
    pub lw_down: f64,
    pub sw_air: f64,
    /// The first pass of the light to the ground and the reflection of the
    /// air, per band: a cell with albedo `α` absorbs
    /// `S_dn (1 − α) / (1 − α R)`.
    pub sw_down: [f64; BANDS],
    pub reflectance: [f64; BANDS],
    /// The light that the column sends back to space, in W/m².
    pub sw_reflected: f64,
    pub cloud_cover: f64,
    /// The lapse rate of the lowest three levels, clipped to [2, 9.8] K/km.
    pub lapse_k_per_km: f64,
    /// The temperature, the humidity, and the wind of the lowest level.
    pub t_a: f64,
    pub q_a: f64,
    pub wind_a: [f64; 2],
    pub boundary: BoundaryOut,
    /// The upward longwave that the surface tiles emit in this step minus the
    /// one that the held radiation took from the ground, in W/m². The air
    /// gets the held value; the coupler returns the difference to the air.
    pub lw_mismatch: f64,
    /// The same, summed over the steps since the last radiation update, in
    /// J/m².
    pub lw_mismatch_since_update: f64,
}

/// The seconds that a thread spends in the parts of the column physics:
/// radiation, convection, condensation, boundary layer.
pub type PartTimes = [f64; 4];

/// Applies the physics of one step to the column.
pub fn step_column(
    x: &ColumnIn,
    st: &mut ColumnState,
    cache: &mut Cache,
    scratch: &mut Scratch,
    out: &mut ColumnOut,
) {
    step_column_timed(x, st, cache, scratch, out, None);
}

/// [`step_column`] that adds the time of its parts to `times`.
pub fn step_column_timed(
    x: &ColumnIn,
    st: &mut ColumnState,
    cache: &mut Cache,
    scratch: &mut Scratch,
    out: &mut ColumnOut,
    mut times: Option<&mut PartTimes>,
) {
    let mut mark = times.as_ref().map(|_| std::time::Instant::now());
    let mut lap = |part: usize, times: &mut Option<&mut PartTimes>| {
        if let (Some(t), Some(m)) = (times.as_deref_mut(), mark.as_mut()) {
            let now = std::time::Instant::now();
            t[part] += (now - *m).as_secs_f64();
            *m = now;
        }
    };
    let phys = x.phys;
    let l = st.t.len();
    assert!(l >= 2, "a column has at least two levels");
    let dt = x.dt;
    let p_s = x.p_half[l];
    *out = ColumnOut::default();
    geopotential(
        x.phi_s,
        x.p_half,
        st.t,
        &mut scratch.phi,
        &mut scratch.phi_half,
    );

    // The radiation.
    if x.update_radiation || !cache.valid {
        clouds::layer_clouds(
            phys,
            &CloudIn {
                p_full: x.p_full,
                t: st.t,
                q: st.q,
                p_s,
                conv_rain: cache.conv_rain,
                conv_base: cache.conv_base,
                conv_top: cache.conv_top,
                water_share: st.tiles[1].share,
            },
            &mut cache.cloud,
        );
        if !phys.clouds {
            cache.cloud.iter_mut().for_each(|c| *c = 0.0);
        }
        cache.cover = clouds::total_cover(&cache.cloud);
        radiation::optical_depth(
            phys,
            x.dry_tau,
            x.p_half,
            st.q,
            st.t,
            &mut scratch.tau,
            &mut scratch.tau_w,
        );
        let t4: f64 = st.tiles.iter().map(|tl| tl.share * tl.t_s.powi(4)).sum();
        let lw = radiation::longwave(
            phys,
            x.p_half,
            &scratch.tau,
            &scratch.tau_w,
            &cache.cloud,
            st.q,
            st.t,
            t4,
            &mut scratch.up,
            &mut scratch.down,
            &mut scratch.lw_work,
            &mut cache.lw_heating,
        );
        let sw = radiation::shortwave(
            phys,
            x.p_half,
            st.q,
            st.t,
            &cache.cloud,
            cache.cover,
            x.insolation,
            radiation::MU0_EFFECTIVE,
            &mut cache.sw_heating,
        );
        cache.olr = lw.olr;
        cache.lw_down = lw.down_surface;
        cache.lw_up = lw.up_surface;
        cache.sw_air = sw.air;
        cache.sw_down = sw.down_surface;
        cache.reflectance = sw.reflectance;
        cache.valid = true;
        cache.lw_mismatch_j = 0.0;
    }
    lap(0, &mut times);
    for k in 0..l {
        st.t[k] += (cache.lw_heating[k] + cache.sw_heating[k]) * dt;
    }

    // The convection and the condensation.
    let conv = convection::sbm(phys, x.p_half, x.p_full, st.t, st.q, dt, scratch);
    out.precip_convective = conv.rain / dt;
    cache.conv_rain = out.precip_convective;
    cache.conv_base = conv.base;
    cache.conv_top = if conv.rain > 0.0 { conv.top } else { None };
    lap(1, &mut times);
    out.precip_large_scale = condensation::condense(phys, x.p_half, x.p_full, st.t, st.q) / dt;

    lap(2, &mut times);
    // The aquaplanet of Frierson et al. (2006) has no dry adjustment: the
    // scheme of Betts and Miller alone sets its profile.
    if phys.gray_profile.is_none() {
        convection::dry_adjust(x.p_half, x.p_full, st.t, st.q, st.u, st.v);
    }

    // The boundary layer. The geopotential is the one of the start of the
    // step; the physics holds it fixed.
    let mut sw_absorbed = [0.0; TILES];
    let mut reflected = 0.0;
    for b in 0..BANDS {
        let s = x.insolation[b];
        let r = cache.reflectance[b];
        reflected += s * r;
        for (i, tile) in st.tiles.iter().enumerate() {
            let a = tile.albedo[b];
            let d = cache.sw_down[b];
            sw_absorbed[i] += d * (1.0 - a) / (1.0 - a * r);
            reflected += tile.share * d * a * (1.0 - r) / (1.0 - a * r);
        }
    }
    let emitted: f64 = st
        .tiles
        .iter()
        .map(|tl| tl.share * SIGMA * tl.t_s.powi(4))
        .sum();
    out.boundary = boundary::solve(
        phys,
        &BoundaryIn {
            p_half: x.p_half,
            p_full: x.p_full,
            phi_s: x.phi_s,
            lw_down: cache.lw_down,
            sw_absorbed,
            oro_a1: x.oro_a1,
            dt,
        },
        st.t,
        st.q,
        st.u,
        st.v,
        st.tiles,
        scratch,
    );

    lap(3, &mut times);
    out.lw_mismatch = emitted + out.boundary.lw_correction - cache.lw_up;
    cache.lw_mismatch_j += out.lw_mismatch * dt;
    out.lw_mismatch_since_update = cache.lw_mismatch_j;
    out.olr = cache.olr;
    out.lw_down = cache.lw_down;
    out.sw_air = cache.sw_air;
    out.sw_down = cache.sw_down;
    out.reflectance = cache.reflectance;
    out.sw_reflected = reflected;
    out.cloud_cover = cache.cover;
    out.t_a = st.t[l - 1];
    out.q_a = st.q[l - 1];
    out.wind_a = [st.u[l - 1], st.v[l - 1]];
    if l >= 3 {
        let dz = (scratch.phi[l - 3] - scratch.phi[l - 1]) / phys.g;
        // Level 0 is the top, so the lowest level is warmer in a column whose
        // temperature falls with height.
        out.lapse_k_per_km = ((st.t[l - 1] - st.t[l - 3]) / dz * 1000.0).clamp(2.0, 9.8);
    }
}
