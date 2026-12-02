//! The atmosphere: the dynamical core and the column physics over a surface
//! that the caller gives (PLAN 7.1).
//!
//! One model step runs `N` steps of the core. The step length follows the
//! largest wind (PLAN 3.3). The physics runs at the start of each block of
//! `k` core steps, with a step of about 30 minutes, and its tendencies of the
//! wind, the temperature, and the humidity act as constants in the `k` steps
//! of the block. The radiation refreshes every 3 hours. The tile
//! temperatures change with the physics inside the model step. The means of
//! the physics steps are the means of the model step.

use std::time::Instant;

use super::boundary::{BoundaryOut, tofd_a1_from_band};
use super::column::{PartTimes, step_column_timed};
use super::{
    BANDS, CP, Cache, ColumnIn, ColumnOut, ColumnState, KAPPA, Physics, R_D, Scratch, TILES, Tile,
};
use crate::coupling::{CoreMeans, SurfaceBlocks};
use crate::dycore::parallel::{Pool, SyncSlice, for_levels};
use crate::dycore::state::saved_len;
use crate::dycore::step::{Core, Params as CoreParams};
use crate::dycore::vertical::Levels;
use crate::grid::Grid;
use crate::model::saturation;
use crate::setup::Setup;

/// The length of a physics step, in s.
pub const PHYSICS_STEP: f64 = 1800.0;
/// The time between two refreshes of the radiation, in s.
pub const RADIATION_STEP: f64 = 3.0 * 3600.0;
/// The levels of the core.
pub const LEVELS: usize = 16;
/// The largest core grid of a model grid.
pub const CORE_MAX: usize = 32;
/// The radius of the Earth, for the cap of the step.
const EARTH_RADIUS: f64 = 6.371_229e6;
/// The wind of the margin: the step length never assumes less.
const WIND_FLOOR: f64 = 50.0;
/// The share by which the step length keeps a margin over the wind.
const WIND_MARGIN: f64 = 1.25;
/// A step count that is at most this share above the need is kept, so the
/// history of the scheme restarts less often.
const KEEP_STEPS: f64 = 1.3;

/// The choices of an atmosphere that do not depend on the world.
#[derive(Clone, Debug)]
pub struct Config {
    pub levels: usize,
    pub threads: usize,
    /// The core grid. `None` is `min(n, 32)` of the model grid.
    pub core_n: Option<usize>,
    pub physics_step: f64,
    pub radiation_step: f64,
    /// The temperature of the reference state of the implicit step of the
    /// core, in K.
    pub t_ref: f64,
    /// The e-folding time of the shortest wave under the `∇⁴` damping, in s.
    pub tau4: f64,
    /// The passes of the smoothing of the height of the core cells, which
    /// the pressure force over the steps of the Earth at the core of 32
    /// needs.
    pub smooth_orography: usize,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            levels: LEVELS,
            threads: std::thread::available_parallelism()
                .map_or(1, |n| n.get())
                .min(8),
            core_n: None,
            physics_step: PHYSICS_STEP,
            radiation_step: RADIATION_STEP,
            t_ref: 300.0,
            tau4: 7200.0,
            smooth_orography: 2,
        }
    }
}

/// The step length that the wind allows (PLAN 3.3), in s: the slow limit
/// 0.61 of the scheme with a safety of 0.7, for the advection and for the
/// Coriolis term, and the cap of the grid.
pub fn max_step(u_max: f64, dx_min: f64, omega: f64, cap: f64) -> f64 {
    let u = u_max.max(1.0);
    let advection = 0.43 * dx_min / u;
    let rotation = 0.6 / (std::f64::consts::SQRT_2 * u / dx_min + 2.0 * omega.abs());
    advection.min(rotation).min(cap)
}

/// The plan of the steps of the core in a model step.
#[derive(Clone, Debug)]
pub struct Planner {
    dx_min: f64,
    dt_cap: f64,
    omega: f64,
    /// The length of a block of physics, in s.
    pub physics_step: f64,
    /// The time between two refreshes of the radiation, in s.
    pub radiation_step: f64,
}

impl Planner {
    /// The longest step of the core with the largest wind `u_max`.
    pub fn allowed(&self, u_max: f64) -> f64 {
        let u_use = (u_max * WIND_MARGIN).max(WIND_FLOOR);
        max_step(u_use, self.dx_min, self.omega, self.dt_cap)
    }

    /// The steps of the core in a model step of `dt_model` seconds with the
    /// largest wind `u_max`, after `n_prev` steps in the step before: the
    /// plan that the CPU makes at the start of a step.
    pub fn steps(&self, u_max: f64, dt_model: f64, n_prev: usize) -> usize {
        let allowed = self.allowed(u_max);
        let need = (dt_model / allowed).ceil().max(1.0) as usize;
        if n_prev >= need && n_prev as f64 <= KEEP_STEPS * need as f64 {
            n_prev
        } else {
            need
        }
    }
}

/// The sea-level pressure of Trenberth, Berry, and Buja (1993), in the form
/// of the CCM3: the temperature of the ground is the one of the lowest level
/// extrapolated by 6.5 K/km, and the limits of 290.5 K and 255 K bound the
/// reduction over high ground. `phi_s` is in m²/s², `t` and `p` are of the
/// lowest level.
pub fn sea_level_pressure(ps: f64, phi_s: f64, g: f64, t: f64, p: f64) -> f64 {
    const GAMMA: f64 = 0.0065;
    let height = phi_s / g;
    if height.abs() < 1e-4 {
        return ps;
    }
    let alpha = R_D * GAMMA / g;
    let mut t_star = t * (1.0 + alpha * (ps / p - 1.0));
    let t0 = t_star + GAMMA * height;
    let mut a = alpha;
    if t0 > 290.5 {
        if t_star <= 290.5 {
            a = R_D * (290.5 - t_star) / phi_s;
        } else {
            a = 0.0;
            t_star = 0.5 * (290.5 + t_star);
        }
    } else if t_star < 255.0 {
        t_star = 0.5 * (255.0 + t_star);
    }
    let beta = phi_s / (R_D * t_star);
    ps * (beta * (1.0 - a * beta / 2.0 + (a * beta).powi(2) / 3.0)).exp()
}

/// What the last model step did, for the tests and the logs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diagnostics {
    /// The length of a step of the core, in s, and the steps in the model
    /// step.
    pub dt: f64,
    pub substeps: usize,
    /// How often the length changed inside the model step.
    pub replans: usize,
    /// The largest wind at the start of the last block, in m/s.
    pub max_wind: f64,
    /// The energy of the air that the fluxes of the physics did not explain
    /// before the fixer, in W/m², and the uniform change of temperature
    /// that the fixer made, in K.
    pub energy_residual: f64,
    pub energy_fix: f64,
    /// The water that the evaporation and the rain did not explain, in
    /// kg/m² of the globe.
    pub water_residual: f64,
    /// The most iterations of a mode of the solve in the last core step.
    pub helmholtz_iterations: usize,
    /// The lowest mixing ratio of the air.
    pub min_q: f64,
}

/// The seconds that the model steps spent so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timers {
    pub dynamics: f64,
    pub physics: f64,
    pub other: f64,
    /// The parts of a model step, in seconds. They stay zero unless
    /// `Atmosphere::profile` is set. The parts of the column physics are
    /// the mean over the threads.
    pub radiation: f64,
    pub convection: f64,
    pub condensation: f64,
    pub boundary: f64,
    /// The column code outside the four parts: the gather of the column and
    /// the sums of the means.
    pub column_rest: f64,
    /// The wind of the cells from the edges, and the tendencies back to the edges.
    pub gather: f64,
    pub scatter: f64,
    pub means: f64,
    pub fixer: f64,
}

/// The persistent part of a column: the tiles and what the physics keeps.
#[derive(Clone, Debug)]
pub(super) struct Column {
    pub tiles: [Tile; TILES],
    pub cache: Cache,
}

/// The sums of the means of a column over the model step.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Sum {
    ta: f64,
    rh: f64,
    qa: f64,
    ps: f64,
    slp: f64,
    exchange: [f64; TILES],
    speed: f64,
    wind10: [f64; 3],
    stress: [f64; 3],
    weight_2m: [f64; TILES],
    precip: f64,
    precip_conv: f64,
    cloud: f64,
    sw_down: [f64; BANDS],
    r_up: [f64; BANDS],
    lw_down: f64,
    lapse: f64,
    sensible: [f64; TILES],
    latent: [f64; TILES],
    lw_net: [f64; TILES],
    conduction: [f64; TILES],
    evaporation: [f64; TILES],
    olr: f64,
    sw_air: f64,
    sw_reflected: f64,
    lw_mismatch: f64,
    ke_heating: f64,
    height_a: f64,
    pressure_a: f64,
    /// The energy that the physics gave the air, in J/m², and the water, in
    /// kg/m².
    energy: f64,
    water: f64,
}

/// The buffers of a thread.
pub(super) struct Work {
    pub(super) scratch: Scratch,
    pub(super) t: Vec<f64>,
    pub(super) q: Vec<f64>,
    pub(super) u: Vec<f64>,
    pub(super) v: Vec<f64>,
    pub(super) t0: Vec<f64>,
    pub(super) q0: Vec<f64>,
    pub(super) u0: Vec<f64>,
    pub(super) v0: Vec<f64>,
    pub(super) p_half: Vec<f64>,
    pub(super) p_full: Vec<f64>,
    pub(super) out: ColumnOut,
    pub(super) times: PartTimes,
    pub(super) times_total: f64,
}

impl Work {
    pub(super) fn new(l: usize) -> Work {
        let v = |n: usize| vec![0.0; n];
        Work {
            scratch: Scratch::new(l),
            t: v(l),
            q: v(l),
            u: v(l),
            v: v(l),
            t0: v(l),
            q0: v(l),
            u0: v(l),
            v0: v(l),
            p_half: v(l + 1),
            p_full: v(l),
            out: ColumnOut::default(),
            times: [0.0; 4],
            times_total: 0.0,
        }
    }
}

/// The items `[0, count)` of thread `t` of `threads`, in one contiguous
/// range, as the loops of the core cut them.
pub(super) fn range(count: usize, threads: usize, t: usize) -> std::ops::Range<usize> {
    let per = count.div_ceil(threads);
    (t * per).min(count)..((t + 1) * per).min(count)
}

pub struct Atmosphere {
    pub core: Core,
    pub(super) core_grid: Grid,
    pub(super) ratio: usize,
    pub(super) cells: usize,
    pub(super) l: usize,
    pub(super) config: Config,
    /// The constants of the physics. A test can change them.
    pub phys: Physics,
    /// The dry optical depth of each core cell. `None` takes
    /// `Setup::dry_tau` in each step.
    pub dry_tau: Option<Vec<f64>>,
    /// The amplitude of the wave of wavenumber 5 that [`Atmosphere::spin_up`]
    /// adds to the temperature, in K, so that a free atmosphere leaves its
    /// symmetry.
    pub perturbation: f64,
    pub(super) oro_a1: Vec<f64>,
    pub(super) cols: Vec<Column>,
    pub(super) sums: Vec<Sum>,
    pub(super) work: Vec<Work>,
    /// The tendencies of the physics at the cells: temperature and mixing
    /// ratio level major, and the wind in the basis of the cell (two per
    /// cell and level).
    pub(super) tend_t: Vec<f64>,
    pub(super) tend_q: Vec<f64>,
    pub(super) tend_w: Vec<f64>,
    pub(super) wind: Vec<f64>,
    pub(super) means: CoreMeans,
    /// The seconds since the radiation was refreshed.
    pub(super) since_radiation: f64,
    pub(super) probe_done: bool,
    #[allow(clippy::type_complexity)]
    pub(super) probe_prev: Option<(
        Vec<f64>,
        Vec<f64>,
        Vec<(Vec<f64>, Vec<f64>)>,
        Vec<f64>,
        Vec<f64>,
    )>,
    /// The steps of the core in the last model step.
    pub(super) n_prev: usize,
    pub(super) dx_min: f64,
    pub(super) dt_cap: f64,
    pub(super) diag: Diagnostics,
    pub timers: Timers,
    /// Whether the step fills the parts of `timers`. It adds a few clock
    /// reads for each column.
    pub profile: bool,
    pub(super) steps: u64,
    /// The carry of the model step that the blocks of physics have not given
    /// the lowest level yet.
    pub(super) carry_e: Vec<f64>,
    pub(super) carry_w: Vec<f64>,
}

impl Atmosphere {
    /// The atmosphere of a world on the model grid, with the core grid
    /// `min(n, 32)`.
    pub fn new(model_grid: &Grid, setup: &Setup) -> Atmosphere {
        Atmosphere::with_config(model_grid, setup, Config::default())
    }

    /// The same with the core grid `core_n` (16, 32, or 64). It divides the
    /// model grid.
    pub fn with_core(model_grid: &Grid, setup: &Setup, core_n: usize) -> Atmosphere {
        Atmosphere::with_config(
            model_grid,
            setup,
            Config {
                core_n: Some(core_n),
                ..Config::default()
            },
        )
    }

    pub fn with_config(model_grid: &Grid, setup: &Setup, config: Config) -> Atmosphere {
        let n = model_grid.n();
        let core_n = config.core_n.unwrap_or_else(|| default_core(n));
        assert!(
            core_n > 0 && n.is_multiple_of(core_n),
            "the core grid {core_n} does not divide the model grid {n}"
        );
        let ratio = n / core_n;
        let core_grid = Grid::new(core_n);
        let cells = core_grid.len();
        let l = config.levels;
        let a = setup.radius_m;
        let p_ref = setup.atmosphere.surface_pressure_pa;
        let (mut phis, variance) = terrain_blocks(model_grid, &core_grid, setup, ratio);
        smooth_heights(&core_grid, &mut phis, config.smooth_orography);
        let params = CoreParams {
            a,
            omega: setup.omega,
            axis: [0.0, 0.0, 1.0],
            gravity: setup.gravity,
            t_ref: config.t_ref,
            tau4: config.tau4,
            div_factor: 2.5,
            sponge: Some((std::f64::consts::TAU / setup.omega.abs()).min(1e7)),
            heating: true,
            tracer_step: config.physics_step,
            tracer_every: 0,
            threads: config.threads,
        };
        let vert = Levels::plan(l, p_ref);
        let mut core = Core::new(&core_grid, vert, params, phis.clone());
        let dx_core = a * (4.0 * std::f64::consts::PI / cells as f64).sqrt();
        let dx_model = dx_core / ratio as f64;
        let (k_lo, k_hi) = (
            std::f64::consts::TAU / dx_core,
            std::f64::consts::PI / (dx_model / 8.0),
        );
        let oro_a1: Vec<f64> = variance
            .iter()
            .map(|&v| tofd_a1_from_band(v, k_lo, k_hi))
            .collect();
        // The surface pressure of a core cell: the hydrostatic pressure of
        // its mean height in an isothermal atmosphere of 288 K.
        for i in 0..cells {
            core.s.ps[i] = p_ref * (-phis[i] / (R_D * 288.0)).exp();
        }
        let dx_min = a * core
            .mesh
            .edge_dist
            .iter()
            .fold(f64::INFINITY, |m, &d| m.min(d));
        let mut phys = Physics::earth();
        phys.g = setup.gravity;
        phys.p0 = setup.params.p0_pa;
        phys.lv = setup.params.lv;
        phys.co2_ppm = setup.atmosphere.co2_ppm;
        let threads = core.pool().threads();
        let ne = core.mesh.edges;
        let _ = ne;
        Atmosphere {
            core,
            ratio,
            cells,
            l,
            cols: (0..cells)
                .map(|_| Column {
                    tiles: [Tile::EMPTY; TILES],
                    cache: Cache::new(l),
                })
                .collect(),
            sums: vec![Sum::default(); cells],
            work: (0..threads).map(|_| Work::new(l)).collect(),
            tend_t: vec![0.0; cells * l],
            tend_q: vec![0.0; cells * l],
            tend_w: vec![0.0; cells * l * 2],
            wind: vec![0.0; cells * l * 2],
            means: CoreMeans::new(cells),
            since_radiation: f64::INFINITY,
            probe_done: false,
            probe_prev: None,
            n_prev: 0,
            dx_min,
            dt_cap: 1800.0 * (32.0 / core_n as f64) * (a / EARTH_RADIUS),
            diag: Diagnostics::default(),
            timers: Timers::default(),
            profile: false,
            steps: 0,
            carry_e: vec![0.0; cells],
            carry_w: vec![0.0; cells],
            core_grid,
            config,
            phys,
            dry_tau: None,
            perturbation: 0.05,
            oro_a1,
        }
    }

    pub fn core_grid(&self) -> &Grid {
        &self.core_grid
    }

    /// The model cells along one side of a core cell.
    pub fn ratio(&self) -> usize {
        self.ratio
    }

    pub fn levels(&self) -> usize {
        self.l
    }

    /// The amplitude of the terrain spectrum of each core cell.
    pub fn oro_a1(&self) -> &[f64] {
        &self.oro_a1
    }

    /// The plan of the steps of the core, which a model of the GPU keeps
    /// after it drops the atmosphere.
    pub fn planner(&self) -> Planner {
        Planner {
            dx_min: self.dx_min,
            dt_cap: self.dt_cap,
            omega: self.core.params.omega,
            physics_step: self.config.physics_step,
            radiation_step: self.config.radiation_step,
        }
    }

    pub fn diagnostics(&self) -> Diagnostics {
        let mut d = self.diag.clone();
        d.helmholtz_iterations = self.core.iterations;
        d
    }

    /// The means of the last model step.
    pub fn means(&self) -> &CoreMeans {
        &self.means
    }

    /// The pressure of the half levels of a column, in Pa.
    pub fn half_pressure(&self, k: usize, ps: f64) -> f64 {
        self.core.vert.half(k, ps)
    }

    /// True when the state is finite and the air is within 50 and 500 K.
    pub fn is_healthy(&self) -> bool {
        let s = &self.core.s;
        s.ps.iter().all(|p| p.is_finite() && *p > 0.0)
            && s.u.iter().all(|x| x.is_finite())
            && s.t.iter().all(|t| t.is_finite() && *t > 50.0 && *t < 500.0)
            && s.q.iter().all(|q| q.is_finite() && *q > -1e-3)
    }

    /// The values of a saved atmosphere of the model grid `n` with the
    /// default levels.
    pub fn state_len(n: usize) -> usize {
        let cells = 6 * default_core(n).pow(2);
        Atmosphere::len_for(cells, LEVELS)
    }

    fn len_for(cells: usize, l: usize) -> usize {
        saved_len(cells, 2 * cells, l) + cells * (3 * l + COLUMN_SCALARS) + GLOBAL_SCALARS
    }

    /// The bytes of an atmosphere of the model grid `n`: the state times the
    /// factor of the work arrays of the core (PLAN 7.3 gives 34 MB at 32),
    /// and the arrays of the physics and of the means.
    pub fn bytes(n: usize) -> u64 {
        Atmosphere::bytes_for(6 * default_core(n).pow(2), LEVELS)
    }

    fn bytes_for(cells: usize, l: usize) -> u64 {
        let state = (Atmosphere::len_for(cells, l) as f64 * 8.0 * 2.6) as u64;
        let physics = (cells * l * 6 * 8 + cells * l * 3 * 8 + 2 * cells * 8) as u64;
        let tables = (cells * (size_of::<Column>() + size_of::<Sum>())) as u64;
        state + physics + tables + CoreMeans::new(1).heap_bytes() * cells as u64
    }

    pub fn heap_bytes(&self) -> u64 {
        Atmosphere::bytes_for(self.cells, self.l)
    }

    /// The state with its time scheme, the radiation of the columns, and
    /// the step plan.
    pub fn state(&self) -> Vec<f64> {
        let mut out = self.core.save();
        for c in &self.cols {
            let k = &c.cache;
            out.extend_from_slice(&k.lw_heating);
            out.extend_from_slice(&k.sw_heating);
            out.extend_from_slice(&k.cloud);
            out.extend_from_slice(&[
                f64::from(u8::from(k.valid)),
                k.cover,
                k.olr,
                k.lw_down,
                k.lw_up,
                k.sw_air,
                k.sw_down[0],
                k.sw_down[1],
                k.reflectance[0],
                k.reflectance[1],
                k.conv_rain,
                k.conv_base as f64,
                k.conv_top.map_or(-1.0, |t| t as f64),
                k.lw_mismatch_j,
            ]);
        }
        out.extend_from_slice(&[self.since_radiation.min(1e30), self.n_prev as f64]);
        out
    }

    pub fn set_state(&mut self, s: &[f64]) -> Result<(), String> {
        let want = Atmosphere::len_for(self.cells, self.l);
        if s.len() != want {
            return Err(format!(
                "a saved atmosphere has {} values, not {want}",
                s.len()
            ));
        }
        let core_len = saved_len(self.cells, 2 * self.cells, self.l);
        self.core.restore(&s[..core_len])?;
        let mut at = core_len;
        let l = self.l;
        for c in &mut self.cols {
            let k = &mut c.cache;
            k.lw_heating.copy_from_slice(&s[at..at + l]);
            k.sw_heating.copy_from_slice(&s[at + l..at + 2 * l]);
            k.cloud.copy_from_slice(&s[at + 2 * l..at + 3 * l]);
            let v = &s[at + 3 * l..at + 3 * l + COLUMN_SCALARS];
            k.valid = v[0] != 0.0;
            k.cover = v[1];
            k.olr = v[2];
            k.lw_down = v[3];
            k.lw_up = v[4];
            k.sw_air = v[5];
            k.sw_down = [v[6], v[7]];
            k.reflectance = [v[8], v[9]];
            k.conv_rain = v[10];
            k.conv_base = v[11] as usize;
            k.conv_top = (v[12] >= 0.0).then_some(v[12] as usize);
            k.lw_mismatch_j = v[13];
            at += 3 * l + COLUMN_SCALARS;
        }
        self.since_radiation = if s[at] >= 1e30 { f64::INFINITY } else { s[at] };
        self.n_prev = s[at + 1] as usize;
        Ok(())
    }

    /// The energy of the air in J: kinetic, internal, potential of the
    /// ground, and latent.
    pub fn total_energy(&mut self) -> f64 {
        self.core.flush_tracers();
        self.core.energy().total + self.phys.lv * self.core.tracer_mass()
    }

    /// The water of the air in kg.
    pub fn total_water(&mut self) -> f64 {
        self.core.flush_tracers();
        self.core.tracer_mass()
    }

    /// One model step of `dt_model` seconds over the surface. The surface
    /// holds the block means at the start of the step.
    pub fn step(&mut self, setup: &Setup, surface: &SurfaceBlocks, dt_model: f64) -> &CoreMeans {
        let t_start = Instant::now();
        let (mut t_dyn, mut t_phys) = (0.0, 0.0);
        assert_eq!(
            surface.cells(),
            self.cells,
            "the surface has the core cells"
        );
        let (n, l) = (self.cells, self.l);
        let area = self.core.params.a * self.core.params.a;
        let sphere = 4.0 * std::f64::consts::PI * area;
        let e0 = self.total_energy();
        let w0 = self.total_water();
        self.begin(surface);
        let tau = match &self.dry_tau {
            Some(v) => v.clone(),
            None => vec![setup.dry_tau; n],
        };
        let (mut steps_left, mut dt) = (0_usize, 0.0);
        let mut replans = 0;
        let mut u_seen = 0.0_f64;
        let mut first = true;
        let mut blocks = 0;
        let mut carried = 0.0;
        while first || steps_left > 0 {
            let t0 = Instant::now();
            self.core.flush_tracers();
            let tg = Instant::now();
            let u_max = self.gather_wind();
            if self.profile {
                self.timers.gather += tg.elapsed().as_secs_f64();
            }
            u_seen = u_seen.max(u_max);
            let u_use = (u_max * WIND_MARGIN).max(WIND_FLOOR);
            let allowed = max_step(u_use, self.dx_min, self.core.params.omega, self.dt_cap);
            if first {
                let need = (dt_model / allowed).ceil().max(1.0) as usize;
                let keep = self.n_prev >= need && self.n_prev as f64 <= KEEP_STEPS * need as f64;
                let count = if keep { self.n_prev } else { need };
                steps_left = count;
                dt = dt_model / count as f64;
                self.n_prev = count;
                first = false;
            } else if dt > allowed * (1.0 + 1e-9) {
                let rest = steps_left as f64 * dt;
                let count = (rest / allowed).ceil().max(1.0) as usize;
                steps_left = count;
                dt = rest / count as f64;
                replans += 1;
            }
            let k = ((self.config.physics_step / dt).round() as usize).max(1);
            let j = k.min(steps_left);
            let dt_block = j as f64 * dt;
            let refresh = self.since_radiation + 1e-6 >= self.config.radiation_step;
            if refresh {
                self.since_radiation = 0.0;
            }
            // The carry goes in with the blocks, evenly over the model step.
            let share = if steps_left == j {
                1.0 - carried
            } else {
                dt_block / dt_model
            };
            carried += share;
            self.apply_carry(share);
            let probe = std::env::var_os("ISO_PROBE").is_some();
            if probe {
                self.probe_check("before physics", dt, u_max, j);
            }
            self.physics(surface, &tau, dt_block, dt_block / dt_model, refresh);
            if probe {
                self.probe_check("after physics", dt, u_max, j);
                self.probe_prev = Some((
                    self.tend_t.clone(),
                    self.tend_q.clone(),
                    self.cols
                        .iter()
                        .map(|c| (c.cache.lw_heating.clone(), c.cache.sw_heating.clone()))
                        .collect(),
                    self.core.s.t.clone(),
                    self.core.s.q.clone(),
                ));
            }
            self.since_radiation += dt_block;
            self.core.params.tracer_every = k.min(crate::dycore::step::MAX_TRACER_STEPS);
            t_phys += t0.elapsed().as_secs_f64();
            let t1 = Instant::now();
            for _ in 0..j {
                self.core.step(dt);
                if probe {
                    self.probe_check("after core step", dt, u_max, j);
                }
            }
            t_dyn += t1.elapsed().as_secs_f64();
            steps_left -= j;
            blocks += 1;
        }
        let _ = blocks;
        self.core.flush_tracers();
        let tf = Instant::now();
        // The energy fixer: the energy of the air changed by the fluxes of
        // the physics, and a uniform temperature takes the rest.
        let e_phys: f64 = fixed_sum(
            self.sums
                .iter()
                .zip(self.core.mesh.cell_area.iter())
                .map(|(s, a)| s.energy * a * area),
        );
        let w_phys: f64 = fixed_sum(
            self.sums
                .iter()
                .zip(self.core.mesh.cell_area.iter())
                .map(|(s, a)| s.water * a * area),
        );
        let carry_e: f64 =
            fixed_sum((0..n).map(|i| surface.carry_e[i] * self.core.mesh.cell_area[i] * area));
        let carry_w: f64 =
            fixed_sum((0..n).map(|i| surface.carry_w[i] * self.core.mesh.cell_area[i] * area));
        // The water fixer: a factor on the mixing ratio closes the water of
        // the air to rounding.
        let e_raw = self.total_energy();
        let w_raw = self.total_water();
        let w_target = w0 + carry_w + w_phys;
        let water_residual = (w_raw - w_target) / sphere;
        if w_raw > 0.0 && w_target > 0.0 {
            let factor = w_target / w_raw;
            self.core.s.q.iter_mut().for_each(|q| *q *= factor);
        }
        let e1 = self.total_energy();
        let missing = e0 + carry_e + e_phys - e1;
        let mass = self.core.mass();
        let fix = missing / (CP * mass);
        for t in self.core.s.t.iter_mut() {
            *t += fix;
        }
        let min_q = self.core.s.q.iter().fold(f64::INFINITY, |m, &q| m.min(q));
        self.diag = Diagnostics {
            dt,
            substeps: self.n_prev,
            replans,
            max_wind: u_seen,
            energy_residual: -(e0 + carry_e + e_phys - e_raw) / (sphere * dt_model),
            energy_fix: fix,
            water_residual,
            helmholtz_iterations: self.core.iterations,
            min_q,
        };
        if self.profile {
            self.timers.fixer += tf.elapsed().as_secs_f64();
        }
        let tm = Instant::now();
        self.publish();
        if self.profile {
            self.timers.means += tm.elapsed().as_secs_f64();
        }
        self.steps += 1;
        let total = t_start.elapsed().as_secs_f64();
        self.timers.dynamics += t_dyn;
        self.timers.physics += t_phys;
        self.timers.other += total - t_dyn - t_phys;
        let _ = l;
        &self.means
    }

    /// Sets the tiles from the surface, adds the carry to the lowest level,
    /// and clears the sums.
    fn begin(&mut self, surface: &SurfaceBlocks) {
        let n = self.cells;
        for i in 0..n {
            for t in 0..TILES {
                self.cols[i].tiles[t] = surface.tile(i, t);
            }
            self.sums[i] = Sum::default();
        }
        self.core.flush_tracers();
        self.carry_e.copy_from_slice(&surface.carry_e);
        self.carry_w.copy_from_slice(&surface.carry_w);
        self.means.clear();
    }

    /// Gives the lowest level the share `share` of the carry of the model
    /// step, which the surface step could not place in the step before.
    fn apply_carry(&mut self, share: f64) {
        let (n, l) = (self.cells, self.l);
        let g = self.phys.g;
        for i in 0..n {
            let (ce, cw) = (self.carry_e[i] * share, self.carry_w[i] * share);
            if ce == 0.0 && cw == 0.0 {
                continue;
            }
            let ps = self.core.s.ps[i];
            let dp = self.core.vert.terms(l - 1, ps).dp;
            // The energy of the carry holds the latent heat of its water,
            // which the vapor brings with it.
            let heat = ce - self.phys.lv * cw;
            self.core.s.t[(l - 1) * n + i] += heat * g / (CP * dp);
            // A negative water takes what it needs from the levels above.
            self.core.s.q[(l - 1) * n + i] += cw * g / dp;
            let mut k = l - 1;
            while self.core.s.q[k * n + i] < 0.0 && k > 0 {
                let deficit = -self.core.s.q[k * n + i] * self.core.vert.terms(k, ps).dp;
                self.core.s.q[k * n + i] = 0.0;
                k -= 1;
                let dpk = self.core.vert.terms(k, ps).dp;
                self.core.s.q[k * n + i] -= deficit / dpk;
            }
        }
    }

    /// Probe: reports the first bad value of the state.
    fn probe_check(&mut self, tag: &str, dt: f64, u_max: f64, j: usize) {
        if self.probe_done {
            return;
        }
        let (n, l) = (self.cells, self.l);
        if tag == "after physics" && self.steps >= 200 {
            let ne0 = self.core.mesh.edges;
            let mut bu = (0.0_f64, 0, 0);
            for k in 0..l {
                for e in 0..ne0 {
                    let u = self.core.s.u[k * ne0 + e].abs();
                    if u > bu.0 {
                        bu = (u, k, e);
                    }
                }
            }
            let mut bt = (0.0_f64, 0, 0);
            for k in 0..l {
                for i in 0..n {
                    let v = self.tend_t[k * n + i].abs();
                    if v > bt.0 {
                        bt = (v, k, i);
                    }
                }
            }
            let c = self.core.mesh.edge_cells[bu.2][0] as usize;
            let (la, lo) = self.core.grid.lat_lon(c);
            let (la2, lo2) = self.core.grid.lat_lon(bt.2);
            eprintln!(
                "BLK step {} umax {:.1} lev {} cell {} ({:.1},{:.1}) | tend_t max {:.2e} lev {} cell {} ({:.1},{:.1}) dt {:.0}",
                self.steps,
                bu.0,
                bu.1,
                c,
                la.to_degrees(),
                lo.to_degrees(),
                bt.0,
                bt.1,
                bt.2,
                la2.to_degrees(),
                lo2.to_degrees(),
                dt
            );
        }
        let ne = self.core.mesh.edges;
        let s = &self.core.s;
        let mut bad: Option<(String, usize, usize)> = None;
        for k in 0..l {
            for i in 0..n {
                let t = s.t[k * n + i];
                let q = s.q[k * n + i];
                if !(t.is_finite() && (100.0..=400.0).contains(&t)) {
                    bad = Some((format!("T={t}"), i, k));
                } else if !(q.is_finite() && (-1.0e-4..=0.1).contains(&q)) {
                    bad = Some((format!("q={q}"), i, k));
                }
                if bad.is_some() {
                    break;
                }
            }
            if bad.is_some() {
                break;
            }
        }
        if bad.is_none() {
            for i in 0..n {
                let p = s.ps[i];
                if !(p.is_finite() && (30000.0..=120000.0).contains(&p)) {
                    bad = Some((format!("ps={p}"), i, 0));
                    break;
                }
            }
        }
        if bad.is_none() {
            'o: for k in 0..l {
                for e in 0..ne {
                    let u = s.u[k * ne + e];
                    if !(u.is_finite() && u.abs() <= 250.0) {
                        bad = Some((
                            format!("u={u} edge {e}"),
                            self.core.mesh.edge_cells[e][0] as usize,
                            k,
                        ));
                        break 'o;
                    }
                }
            }
        }
        let Some((what, i, k)) = bad else { return };
        self.probe_done = true;
        let (lat, lon) = self.core.grid.lat_lon(i);
        eprintln!(
            "PROBE FIRST BAD step {} {tag}: {what} cell {i} level {k} lat {:.2} lon {:.2} dt {dt} substeps_in_block {j} u_max_before {u_max} n_cells {n}",
            self.steps,
            lat.to_degrees(),
            lon.to_degrees()
        );
        let col = |v: &[f64], z: usize| {
            (0..l)
                .map(|k| format!("{:.4e}", v[k * n + z]))
                .collect::<Vec<_>>()
                .join(" ")
        };
        eprintln!("T now  : {}", col(&s.t, i));
        eprintln!("q now  : {}", col(&s.q, i));
        eprintln!("ps now {}", s.ps[i]);
        eprintln!("tend_t : {}", col(&self.tend_t, i));
        eprintln!("tend_q : {}", col(&self.tend_q, i));
        let c = &self.cols[i].cache;
        eprintln!("lw_heating K/s: {:?}", c.lw_heating);
        eprintln!("sw_heating K/s: {:?}", c.sw_heating);
        eprintln!(
            "cloud {:?} olr {} lw_down {} lw_up {} conv_base {} conv_top {:?}",
            c.cloud, c.olr, c.lw_down, c.lw_up, c.conv_base, c.conv_top
        );
        if let Some((tt, tq, lws, t, q)) = &self.probe_prev {
            eprintln!("PREVIOUS BLOCK at this cell:");
            eprintln!("T prev : {}", col(t, i));
            eprintln!("q prev : {}", col(q, i));
            eprintln!("tend_t : {}", col(tt, i));
            eprintln!("tend_q : {}", col(tq, i));
            eprintln!("lw_heating K/s: {:?}", lws[i].0);
            eprintln!("sw_heating K/s: {:?}", lws[i].1);
        }
        // the neighbors' wind
        let edges = &self.core.mesh.cell_edges[i];
        for e in edges {
            eprintln!(
                "edge {e} u by level: {}",
                (0..l)
                    .map(|k| format!("{:.1}", s.u[k * ne + *e as usize]))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
        let tmax = (0..n * l)
            .map(|x| s.t[x])
            .filter(|v| v.is_finite())
            .fold(f64::MIN, f64::max);
        let nbad = (0..n * l).filter(|&x| !s.t[x].is_finite()).count();
        eprintln!("count nonfinite T {nbad} of {}; max finite T {tmax}", n * l);
    }

    /// The wind of the cells in the basis of each cell, and the largest
    /// speed.
    fn gather_wind(&mut self) -> f64 {
        let (n, l) = (self.cells, self.l);
        let ne = self.core.mesh.edges;
        let core = &self.core;
        let mesh = &core.mesh;
        let u = &core.s.u;
        for_levels(core.pool(), l, [(&mut self.wind, 2 * n)], |k, [w]| {
            for i in 0..n {
                let edges = &mesh.cell_edges[i];
                let r = &mesh.rec_cov[i];
                let f = edges.map(|e| u[k * ne + e as usize]);
                let v: [f64; 3] = std::array::from_fn(|c| {
                    r[0][c] * f[0] + r[1][c] * f[1] + r[2][c] * f[2] + r[3][c] * f[3]
                });
                let [e1, e2] = &mesh.basis[i];
                w[2 * i] = v[0] * e1[0] + v[1] * e1[1] + v[2] * e1[2];
                w[2 * i + 1] = v[0] * e2[0] + v[1] * e2[1] + v[2] * e2[2];
            }
        });
        let mut best = 0.0_f64;
        for w in self.wind.as_chunks::<2>().0 {
            best = best.max(w[0] * w[0] + w[1] * w[1]);
        }
        best.sqrt()
    }

    /// The physics of one block: the columns on the pool, the tendencies of
    /// the state, and the sums of the means with the weight `weight`.
    fn physics(
        &mut self,
        surface: &SurfaceBlocks,
        dry_tau: &[f64],
        dt: f64,
        weight: f64,
        refresh: bool,
    ) {
        let (n, l) = (self.cells, self.l);
        let profile = self.profile;
        let t_cols = Instant::now();
        {
            let Atmosphere {
                core,
                cols,
                sums,
                work,
                tend_t,
                tend_q,
                tend_w,
                wind,
                phys,
                oro_a1,
                ..
            } = self;
            let core: &Core = core;
            let pool = core.pool();
            let threads = pool.threads();
            let cols_s = SyncSlice::new(cols);
            let sums_s = SyncSlice::new(sums);
            let work_s = SyncSlice::new(work);
            let tt = SyncSlice::new(tend_t);
            let tq = SyncSlice::new(tend_q);
            let tw = SyncSlice::new(tend_w);
            let wind: &[f64] = wind;
            let phys: &Physics = phys;
            let oro: &[f64] = oro_a1;
            pool.run(&|t| {
                // SAFETY: each thread has its own buffer and its own cells.
                let w = unsafe { &mut work_s.part(t, 1)[0] };
                let t_thread = Instant::now();
                w.times = [0.0; 4];
                for i in range(n, threads, t) {
                    let (col, sum) =
                        unsafe { (&mut cols_s.part(i, 1)[0], &mut sums_s.part(i, 1)[0]) };
                    column_step(
                        core, phys, surface, dry_tau[i], oro[i], i, wind, dt, weight, refresh, w,
                        col, sum, profile,
                    );
                    for k in 0..l {
                        unsafe {
                            tt.part(k * n + i, 1)[0] = (w.t[k] - w.t0[k]) / dt;
                            tq.part(k * n + i, 1)[0] = (w.q[k] - w.q0[k]) / dt;
                            let p = tw.part((k * n + i) * 2, 2);
                            p[0] = (w.u[k] - w.u0[k]) / dt;
                            p[1] = (w.v[k] - w.v0[k]) / dt;
                        }
                    }
                }
                if profile {
                    w.times_total = t_thread.elapsed().as_secs_f64();
                }
            });
        }
        let t_scatter = Instant::now();
        if profile {
            let th = self.work.len().max(1) as f64;
            let t = &mut self.timers;
            let mut sum = [0.0; 4];
            let mut total = 0.0;
            for w in &self.work {
                for (a, b) in sum.iter_mut().zip(&w.times) {
                    *a += b;
                }
                total += w.times_total;
            }
            t.radiation += sum[0] / th;
            t.convection += sum[1] / th;
            t.condensation += sum[2] / th;
            t.boundary += sum[3] / th;
            let parts: f64 = sum.iter().sum();
            t.column_rest += (total - parts) / th;
            let _ = t_cols;
        }
        // The tendencies of the state. The wind of a cell goes back to the
        // edges as the mean of its two cells, along the edge.
        let Atmosphere {
            core,
            tend_t,
            tend_q,
            tend_w,
            ..
        } = self;
        let ne = core.mesh.edges;
        core.with_physics(|pool: &Pool, mesh, tend| {
            tend.t.copy_from_slice(tend_t);
            tend.q.copy_from_slice(tend_q);
            let tw: &[f64] = tend_w;
            for_levels(pool, l, [(&mut tend.u, ne)], |k, [du]| {
                let dv = |c: usize| {
                    let [e1, e2] = &mesh.basis[c];
                    let (a, b) = (tw[(k * n + c) * 2], tw[(k * n + c) * 2 + 1]);
                    std::array::from_fn::<f64, 3, _>(|x| a * e1[x] + b * e2[x])
                };
                for e in 0..ne {
                    let [c1, c2] = mesh.edge_cells[e];
                    let (v1, v2) = (dv(c1 as usize), dv(c2 as usize));
                    let t = &mesh.edge_t[e];
                    du[e] = 0.5
                        * ((v1[0] + v2[0]) * t[0]
                            + (v1[1] + v2[1]) * t[1]
                            + (v1[2] + v2[2]) * t[2]);
                }
            });
        });
        if profile {
            self.timers.scatter += t_scatter.elapsed().as_secs_f64();
        }
    }

    /// Copies the sums of the columns to the means of the step.
    fn publish(&mut self) {
        let m = &mut self.means;
        for (i, (s, c)) in self.sums.iter().zip(&self.cols).enumerate() {
            m.ta[i] = s.ta;
            m.rh[i] = s.rh;
            m.qa[i] = s.qa;
            m.ps[i] = s.ps;
            m.slp[i] = s.slp;
            m.speed[i] = s.speed;
            for a in 0..3 {
                m.wind10[3 * i + a] = s.wind10[a];
                m.stress[3 * i + a] = s.stress[a];
            }
            for t in 0..TILES {
                let j = i * TILES + t;
                m.exchange[j] = s.exchange[t];
                m.weight_2m[j] = s.weight_2m[t];
                m.sensible[j] = s.sensible[t];
                m.latent[j] = s.latent[t];
                m.lw_net[j] = s.lw_net[t];
                m.conduction[j] = s.conduction[t];
                m.evaporation[j] = s.evaporation[t];
                m.ts_end[j] = c.tiles[t].t_s;
            }
            m.precip[i] = s.precip;
            m.precip_conv[i] = s.precip_conv;
            m.cloud[i] = s.cloud;
            for b in 0..BANDS {
                m.sw_down[i * BANDS + b] = s.sw_down[b];
                m.r_up[i * BANDS + b] = s.r_up[b];
            }
            m.lw_down[i] = s.lw_down;
            m.lapse[i] = s.lapse;
            m.olr[i] = s.olr;
            m.sw_air[i] = s.sw_air;
            m.sw_reflected[i] = s.sw_reflected;
            m.lw_mismatch[i] = s.lw_mismatch;
            m.ke_heating[i] = s.ke_heating;
            m.height_a[i] = s.height_a;
            m.pressure_a[i] = s.pressure_a;
        }
    }
}

/// The scalars of a saved column after its three arrays, and of the saved
/// atmosphere after its columns.
const COLUMN_SCALARS: usize = 14;
const GLOBAL_SCALARS: usize = 2;

/// The core grid of the model grid `n`: the largest divisor of `n` up to 32.
pub fn default_core(n: usize) -> usize {
    (1..=CORE_MAX.min(n))
        .rev()
        .find(|d| n.is_multiple_of(*d))
        .unwrap_or(1)
}

/// The sum in the order of the iterator, with Neumaier's compensation.
pub(super) fn fixed_sum(values: impl Iterator<Item = f64>) -> f64 {
    let (mut sum, mut lost) = (0.0_f64, 0.0_f64);
    for x in values {
        let t = sum + x;
        lost += if sum.abs() >= x.abs() {
            (sum - t) + x
        } else {
            (x - t) + sum
        };
        sum = t;
    }
    sum + lost
}

/// `passes` passes of the mean of each cell, with twice the weight of the cell,
/// and its four neighbors.
fn smooth_heights(grid: &Grid, phis: &mut [f64], passes: usize) {
    for _ in 0..passes {
        let old = phis.to_vec();
        for (i, p) in phis.iter_mut().enumerate() {
            let around: f64 = grid.edges(i).iter().map(|e| old[e.neighbor as usize]).sum();
            *p = (2.0 * old[i] + around) / 6.0;
        }
    }
}

/// The mean geopotential of the ground of each core cell and the variance
/// of its terrain, in m²/s² and m²: the variance inside each model cell
/// from its height bands, and the variance of the cell means in the block.
fn terrain_blocks(model: &Grid, core: &Grid, setup: &Setup, ratio: usize) -> (Vec<f64>, Vec<f64>) {
    let cells = core.len();
    let mut count = vec![0.0; cells];
    let (mut sum, mut sum2, mut inner) = (vec![0.0; cells], vec![0.0; cells], vec![0.0; cells]);
    for i in 0..model.len() {
        let (f, x, y) = model.face_xy(i);
        let c = core.index(f, x / ratio, y / ratio);
        let h = setup.height_m[i];
        let bands = &setup.band_height_m[i];
        let relief = &setup.band_relief_m[i];
        let within: f64 = (0..bands.len())
            .map(|b| relief[b] * relief[b] + (bands[b] - h).powi(2))
            .sum::<f64>()
            / bands.len() as f64;
        count[c] += 1.0;
        sum[c] += h;
        sum2[c] += h * h;
        inner[c] += if setup.land[i] { within } else { 0.0 };
    }
    let g = setup.gravity;
    let mut phis = vec![0.0; cells];
    let mut var = vec![0.0; cells];
    for c in 0..cells {
        let mean = sum[c] / count[c];
        phis[c] = g * mean;
        var[c] = inner[c] / count[c] + (sum2[c] / count[c] - mean * mean).max(0.0);
    }
    (phis, var)
}

/// The physics of one column for one block. It fills the buffers of the
/// thread with the new state and adds to the sums of the means.
#[allow(clippy::too_many_arguments)]
fn column_step(
    core: &Core,
    phys: &Physics,
    surface: &SurfaceBlocks,
    dry_tau: f64,
    oro_a1: f64,
    i: usize,
    wind: &[f64],
    dt: f64,
    weight: f64,
    refresh: bool,
    w: &mut Work,
    col: &mut Column,
    sum: &mut Sum,
    profile: bool,
) {
    let n = core.mesh.cells;
    let l = w.t.len();
    let s = &core.s;
    let ps = s.ps[i];
    for k in 0..=l {
        w.p_half[k] = core.vert.half(k, ps);
    }
    for k in 0..l {
        w.p_full[k] = 0.5 * (w.p_half[k] + w.p_half[k + 1]);
        w.t[k] = s.t[k * n + i];
        w.q[k] = s.q[k * n + i];
        w.u[k] = wind[(k * n + i) * 2];
        w.v[k] = wind[(k * n + i) * 2 + 1];
    }
    w.t0.copy_from_slice(&w.t);
    w.q0.copy_from_slice(&w.q);
    w.u0.copy_from_slice(&w.u);
    w.v0.copy_from_slice(&w.v);
    let x = ColumnIn {
        phys,
        p_half: &w.p_half,
        p_full: &w.p_full,
        phi_s: core.phis[i],
        oro_a1,
        insolation: [
            surface.insolation[i * BANDS],
            surface.insolation[i * BANDS + 1],
        ],
        dry_tau,
        dt,
        update_radiation: refresh,
    };
    let mut st = ColumnState {
        t: &mut w.t,
        q: &mut w.q,
        u: &mut w.u,
        v: &mut w.v,
        tiles: &mut col.tiles,
    };
    step_column_timed(
        &x,
        &mut st,
        &mut col.cache,
        &mut w.scratch,
        &mut w.out,
        if profile { Some(&mut w.times) } else { None },
    );
    let out = &w.out;
    let b: &BoundaryOut = &out.boundary;
    let [e1, e2] = &core.mesh.basis[i];
    let to3 = |a: f64, b: f64| -> [f64; 3] { std::array::from_fn(|c| a * e1[c] + b * e2[c]) };
    let (g, p_a) = (phys.g, w.p_full[l - 1]);
    let (qs, _) = saturation(out.t_a, p_a);
    let speed = (out.wind_a[0].powi(2) + out.wind_a[1].powi(2)).sqrt();
    sum.ta += weight * out.t_a;
    sum.rh += weight * out.q_a / qs;
    sum.qa += weight * out.q_a;
    sum.ps += weight * ps;
    sum.slp += weight * sea_level_pressure(ps, core.phis[i], g, out.t_a, p_a);
    sum.height_a += weight * b.z_a;
    sum.pressure_a += weight * p_a;
    sum.speed += weight * speed;
    // The wind at 10 m: the neutral log profile of each tile, by share.
    let (mut f10, mut energy_flux, mut water_flux) = (0.0, 0.0, 0.0);
    for t in 0..TILES {
        let tile = &col.tiles[t];
        let fl = &b.tiles[t];
        sum.exchange[t] += weight * fl.exchange;
        sum.sensible[t] += weight * fl.sensible;
        sum.latent[t] += weight * fl.latent;
        sum.lw_net[t] += weight * fl.lw_net;
        sum.conduction[t] += weight * fl.conduction;
        sum.evaporation[t] += weight * fl.evaporation;
        if tile.share > 0.0 {
            let z0 = tile.z0;
            let z_a = b.z_a.max(10.0);
            f10 += tile.share * ((10.0 / z0).ln() / (z_a / z0).ln()).clamp(0.0, 1.0);
            let w2 = (((2.0 + z0) / z0).ln() / ((b.z_a + z0) / z0).ln()).clamp(0.0, 1.0);
            sum.weight_2m[t] += weight * w2;
            energy_flux += tile.share * (fl.sensible + fl.latent - fl.lw_net);
            water_flux += tile.share * fl.evaporation;
        }
    }
    let wind10 = to3(out.wind_a[0] * f10, out.wind_a[1] * f10);
    let stress = to3(b.stress[0] + b.oro_stress[0], b.stress[1] + b.oro_stress[1]);
    for c in 0..3 {
        sum.wind10[c] += weight * wind10[c];
        sum.stress[c] += weight * stress[c];
    }
    let precip = out.precip_convective + out.precip_large_scale;
    sum.precip += weight * precip;
    sum.precip_conv += weight * out.precip_convective;
    sum.cloud += weight * out.cloud_cover;
    for band in 0..BANDS {
        sum.sw_down[band] += weight * out.sw_down[band];
        sum.r_up[band] += weight * out.reflectance[band];
    }
    sum.lw_down += weight * out.lw_down;
    sum.lapse += weight * out.lapse_k_per_km;
    sum.olr += weight * out.olr;
    sum.sw_air += weight * out.sw_air;
    sum.sw_reflected += weight * out.sw_reflected;
    sum.lw_mismatch += weight * out.lw_mismatch;
    sum.ke_heating += weight * b.ke_heating;
    // The energy of the air: the light it absorbs, the net longwave of the
    // air (the surface fluxes of the tiles with the mismatch of the held
    // radiation), the outgoing longwave, and the heat of the surface.
    sum.energy += dt * (out.sw_air - out.olr + energy_flux - out.lw_mismatch);
    sum.water += dt * (water_flux - precip);
    let _ = (KAPPA, CP);
}
