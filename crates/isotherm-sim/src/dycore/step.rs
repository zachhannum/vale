//! The dry core: the hydrostatic primitive equations of Simmons and
//! Burridge (1981) on the C-grid, stepped with Adams–Bashforth of the third
//! order for the slow terms and AI2* for the linear gravity waves (Durran
//! and Blossey 2012), one Helmholtz solve for each vertical mode.
//!
//! One step: the full tendency `N` of the state `x^n`; the linear part `𝔏`
//! about the resting isothermal reference; the predictor `x*` with the
//! slow terms `𝔖 = N − 𝔏`; the Helmholtz solves; the new state; the
//! transport of the humidity with the mass fluxes of the step; the
//! hyperdiffusion, the sponge, and the frictional heating.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use crate::dycore::Mesh;
use crate::dycore::cases::coriolis;
use crate::dycore::horizontal::{
    Work, cells_to_midpoints, covariant_to_cells, divergence, gradient, helmholtz_stencil,
    normal_wind, vorticity, vorticity_term,
};
use crate::dycore::implicit::Implicit;
use crate::dycore::parallel::{
    Pool, SyncSlice, for_chunks, for_each, for_levels, for_levels_with, for_threads,
};
use crate::dycore::state::{self, History, State};
use crate::dycore::tracer::{Reconstruction, Tracer};
use crate::dycore::vertical::{CP, KAPPA, Levels, R, Reference, Terms, ln_full};
use crate::grid::{Grid, Vector, dot};
use crate::solver::Solver;

/// The most steps of the core in one step of the tracers.
pub const MAX_TRACER_STEPS: usize = 4;

/// The largest outflow of a cell in one step of the transport of a tracer, as
/// a share of its mass.
const TRACER_COURANT: f64 = 0.8;

/// The most levels of a core.
pub const MAX_LEVELS: usize = 64;

/// The planet and the numerical choices.
#[derive(Clone, Debug)]
pub struct Params {
    /// The radius.
    pub a: f64,
    pub omega: f64,
    pub axis: Vector,
    /// The gravity, for the energy only.
    pub gravity: f64,
    /// The temperature of the reference state of the implicit step.
    pub t_ref: f64,
    /// The e-folding time of the shortest wave under the `∇⁴` damping, in s.
    pub tau4: f64,
    /// The factor of the damping of the divergence.
    pub div_factor: f64,
    /// The damping time of the wind of the top level, if there is a sponge.
    pub sponge: Option<f64>,
    /// The kinetic energy that the damping removes heats the air.
    pub heating: bool,
    /// The step of the transport of the tracers in s. The tracers move
    /// every few steps of the core with the sum of the mass fluxes of those
    /// steps.
    pub tracer_step: f64,
    /// The number of steps of the core between two transports of the
    /// tracers, or 0 for the number that makes `tracer_step`, at most
    /// [`MAX_TRACER_STEPS`].
    pub tracer_every: usize,
    pub threads: usize,
}

impl Params {
    pub fn earth() -> Params {
        Params {
            a: 6.37122e6,
            omega: 7.292e-5,
            axis: [0.0, 0.0, 1.0],
            gravity: 9.80616,
            t_ref: 300.0,
            tau4: 7200.0,
            div_factor: 2.5,
            sponge: None,
            heating: false,
            tracer_step: 3600.0,
            tracer_every: 0,
            threads: 1,
        }
    }
}

/// The tendencies of the physics, which a core adds in each of its steps:
/// the covariant wind at the edges in m/s², and the temperature in K/s and
/// the mixing ratio in 1/s at the cells, level major. The physics sets them
/// once for each of its steps, so they stay the same over the steps of the
/// core in it.
#[derive(Clone, Debug)]
pub struct Tendencies {
    pub u: Vec<f64>,
    pub t: Vec<f64>,
    pub q: Vec<f64>,
    active: bool,
}

/// The energy of the atmosphere in J.
#[derive(Clone, Copy, Debug)]
pub struct Energy {
    pub kinetic: f64,
    pub internal: f64,
    pub potential: f64,
    pub total: f64,
}

/// The buffers of the damping of one level.
struct Damp {
    v: Vec<Vector>,
    un: Vec<f64>,
    dc: Vec<f64>,
    z: Vec<f64>,
    e: [Vec<f64>; 4],
    ke: Vec<f64>,
    lap: Vec<f64>,
    lap2: Vec<f64>,
    /// The temperature less the reference profile.
    dev: Vec<f64>,
}

/// The buffers of one level.
struct Level {
    w: Work,
}

/// The arrays of one step.
struct Scratch {
    dp: Vec<f64>,
    lam: Vec<f64>,
    alp: Vec<f64>,
    pup: Vec<f64>,
    /// `ln p` of the levels, see [`ln_full`].
    lnp: Vec<f64>,
    /// The temperature less the reference profile.
    tdev: Vec<f64>,
    divf: Vec<f64>,
    un_n: Vec<f64>,
    mdot: Vec<f64>,
    phi: Vec<f64>,
    omp: Vec<f64>,
    dpsdt: Vec<f64>,
    nu: Vec<f64>,
    nt: Vec<f64>,
    g: Vec<f64>,
    dd: Vec<f64>,
    lin_u: Vec<f64>,
    lin_t: Vec<f64>,
    ustar: Vec<f64>,
    tstar: Vec<f64>,
    fstar: Vec<f64>,
    fsum: Vec<f64>,
    psstar: Vec<f64>,
    gstar: Vec<f64>,
    dstar: Vec<f64>,
    rho: Vec<f64>,
    gnew: Vec<f64>,
    dnew: Vec<f64>,
    feff: Vec<f64>,
    mass: Vec<f64>,
    divc: Vec<f64>,
    ones: Vec<f64>,
}

pub struct Core {
    pub grid: Grid,
    pub mesh: Mesh,
    pub vert: Levels,
    pub params: Params,
    pub imp: Implicit,
    pub s: State,
    /// The geopotential of the ground at the cells.
    pub phis: Vec<f64>,
    /// The Coriolis parameter at the vertices.
    pub f: Vec<f64>,
    pub hist: History,
    /// The reference profile of the pressure force, or `None` for the
    /// isothermal profile at `t_ref`.
    pub reference: Option<Reference>,
    phys: Tendencies,
    /// `+1` if the first vertex of an edge is ahead of the second along `s`.
    /// `−tn · vsign / length` of each edge, for the rotational part of the
    /// Laplacian of the wind.
    rot_w: Vec<f64>,
    sc: Scratch,
    lv: Vec<Level>,
    /// The buffers of the damping, one for each thread.
    damp: Vec<Damp>,
    solvers: Vec<Solver>,
    pool: Pool,
    tracers: Vec<Tracer>,
    /// The coefficient of the damping.
    pub nu4: f64,
    dx_ratio: f64,
    /// The most GMRES iterations of a mode in the last step.
    pub iterations: usize,
    /// The seconds of each phase of the steps so far, see [`PHASES`].
    pub phase_time: [f64; PHASES.len()],
    /// Whether each step records its Courant numbers into `courant`.
    pub track_courant: bool,
    /// The largest Courant numbers of the steps since the last
    /// `reset_courant`.
    pub courant: Courant,
}

/// The largest Courant numbers of the steps of the core.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Courant {
    /// For each half level `k` (`0` is the top, `levels` the ground): the
    /// largest `|mdot| dt / dp` with `dp` of the thinner layer next to it.
    pub vertical: Vec<f64>,
    /// The largest `|u| dt / d` over the edges and levels.
    pub horizontal: f64,
    /// The length of the last step, in s.
    pub dt: f64,
}

/// The clock of the phases of one step.
struct Lap {
    t0: Instant,
    time: [f64; PHASES.len()],
}

impl Lap {
    fn new() -> Lap {
        Lap {
            t0: Instant::now(),
            time: [0.0; PHASES.len()],
        }
    }

    fn mark(&mut self, phase: usize) {
        let now = Instant::now();
        self.time[phase] += (now - self.t0).as_secs_f64();
        self.t0 = now;
    }
}

/// The phases that [`Core::phase_time`] counts.
pub const PHASES: [&str; 9] = [
    "tendency",
    "slow terms",
    "predictor",
    "solves",
    "update",
    "tracer horizontal",
    "tracer vertical",
    "damping",
    "history",
];

/// The cells of a chunk, in tiles that stay in the cache of the core while a
/// transform walks over all levels.
const TILE: usize = 128;

fn tiles(len: usize) -> impl Iterator<Item = std::ops::Range<usize>> {
    (0..len).step_by(TILE).map(move |a| a..(a + TILE).min(len))
}

fn zeros(n: usize) -> Vec<f64> {
    vec![0.0; n]
}

impl Core {
    pub fn new(grid: &Grid, vert: Levels, params: Params, phis: Vec<f64>) -> Core {
        let mesh = Mesh::new(grid);
        let (n, ne, l) = (mesh.cells, mesh.edges, vert.count());
        assert!(l <= MAX_LEVELS);
        assert_eq!(phis.len(), n);
        let imp = Implicit::new(&vert, params.t_ref, &phis);
        let f = coriolis(&mesh, params.omega, params.axis);
        let rot_w = rot_weights(&mesh);
        let (nv, nl) = (mesh.vertices, l);
        let lv = (0..nl)
            .map(|_| Level {
                w: Work::new(&mesh),
            })
            .collect();
        let threads = params.threads.clamp(1, 64);
        let mut solvers = vec![Solver::with_operator(grid, helmholtz_stencil)];
        for _ in 1..threads.min(l) {
            let next = solvers[0].sibling();
            solvers.push(next);
        }
        let first = Tracer::new(grid, &mesh, Reconstruction::Quadratic, true);
        let tracers = (0..l).map(|_| first.sibling(&mesh)).collect();
        let c = || zeros(n * l);
        let e = || zeros(ne * l);
        let sc = Scratch {
            dp: c(),
            lam: c(),
            alp: c(),
            pup: c(),
            lnp: c(),
            tdev: c(),
            divf: c(),
            un_n: e(),
            mdot: zeros(n * (l + 1)),
            phi: c(),
            omp: c(),
            dpsdt: zeros(n),
            nu: e(),
            nt: c(),
            g: c(),
            dd: c(),
            lin_u: e(),
            lin_t: c(),
            ustar: e(),
            tstar: c(),
            fstar: e(),
            fsum: zeros(ne),
            psstar: zeros(n),
            gstar: c(),
            dstar: c(),
            rho: c(),
            gnew: c(),
            dnew: c(),
            feff: e(),
            mass: c(),
            divc: zeros(n),
            ones: vec![1.0; n],
        };
        let dist = &mesh.edge_dist;
        let mean = dist.iter().sum::<f64>() / dist.len() as f64;
        let min = dist.iter().cloned().fold(f64::INFINITY, f64::min);
        let nu4 = (params.a * mean).powi(4) / (64.0 * params.tau4);
        let mut s = State::new(n, ne, l);
        s.ps.fill(vert.p_ref);
        let hist = History::new(n, ne, l, params.t_ref);
        Core {
            grid: grid.clone(),
            mesh,
            vert,
            params,
            imp,
            s,
            phis,
            f,
            hist,
            reference: None,
            phys: Tendencies {
                u: zeros(ne * l),
                t: zeros(n * l),
                q: zeros(n * l),
                active: false,
            },
            rot_w,
            sc,
            lv,
            damp: (0..threads)
                .map(|_| Damp {
                    v: vec![[0.0; 3]; n],
                    un: zeros(ne),
                    dc: zeros(n),
                    z: zeros(nv),
                    e: [zeros(ne), zeros(ne), zeros(ne), zeros(ne)],
                    ke: zeros(n),
                    lap: zeros(n),
                    lap2: zeros(n),
                    dev: zeros(n),
                })
                .collect(),
            solvers,
            pool: Pool::new(threads),
            tracers,
            nu4,
            dx_ratio: mean / min,
            iterations: 0,
            phase_time: [0.0; PHASES.len()],
            track_courant: false,
            courant: Courant::default(),
        }
    }

    pub fn levels(&self) -> usize {
        self.vert.count()
    }

    /// The tendencies of the physics, to fill. Each step of the core adds
    /// them to the state until [`Core::clear_physics`].
    pub fn physics_mut(&mut self) -> &mut Tendencies {
        self.phys.active = true;
        &mut self.phys
    }

    /// The pool of threads of the core.
    pub fn pool(&self) -> &Pool {
        &self.pool
    }

    /// Fills the tendencies of the physics on the pool of the core. The
    /// closure gets the pool, the mesh, and the tendencies.
    pub fn with_physics<R>(&mut self, f: impl FnOnce(&Pool, &Mesh, &mut Tendencies) -> R) -> R {
        self.phys.active = true;
        f(&self.pool, &self.mesh, &mut self.phys)
    }

    /// Sets the tendencies of the physics to 0.
    pub fn clear_physics(&mut self) {
        let p = &mut self.phys;
        p.u.fill(0.0);
        p.t.fill(0.0);
        p.q.fill(0.0);
        p.active = false;
    }

    /// The state and the history as one list of numbers.
    pub fn save(&self) -> Vec<f64> {
        let mut out = Vec::new();
        state::save(&self.s, &self.hist, &mut out);
        out
    }

    pub fn restore(&mut self, data: &[f64]) -> Result<(), String> {
        state::restore(&mut self.s, &mut self.hist, data)?;
        if self.hist.t_ref != self.imp.t_ref {
            self.imp = Implicit::new(&self.vert, self.hist.t_ref, &self.phis);
        }
        Ok(())
    }

    /// The pressure difference of each level, `δp[k * cells + i]`.
    pub fn dp(&self) -> Vec<f64> {
        let n = self.mesh.cells;
        let mut out = zeros(n * self.levels());
        for k in 0..self.levels() {
            for i in 0..n {
                out[k * n + i] = self.vert.terms(k, self.s.ps[i]).dp;
            }
        }
        out
    }

    /// The tendencies `N` of the state, into `sc.nu` and `sc.nt`, with the
    /// diagnostics of the levels in `lv` and the arrays of `sc`.
    fn tendency(&mut self) {
        let Core {
            mesh,
            vert,
            params,
            pool,
            s,
            phis,
            f,
            sc,
            lv,
            reference,
            ..
        } = self;
        let (n, ne, l) = (mesh.cells, mesh.edges, vert.count());
        let a = params.a;
        let _ = phis;
        let reference =
            reference.unwrap_or_else(|| Reference::isothermal(params.t_ref, vert.p_ref));
        for_levels(
            pool,
            l,
            [
                (&mut sc.dp, n),
                (&mut sc.lam, n),
                (&mut sc.alp, n),
                (&mut sc.pup, n),
                (&mut sc.lnp, n),
                (&mut sc.tdev, n),
            ],
            |k, [dp, lam, alp, pup, lnp, tdev]| {
                for i in 0..n {
                    let t = vert.terms(k, s.ps[i]);
                    dp[i] = t.dp;
                    lam[i] = t.lam;
                    alp[i] = t.alpha;
                    pup[i] = t.up;
                    lnp[i] = ln_full(&t);
                    tdev[i] = s.t[k * n + i] - reference.t(lnp[i]);
                }
            },
        );
        let (dp, u, temp) = (&sc.dp, &s.u, &s.t);
        for_each(
            pool,
            lv,
            [(&mut sc.divf, n), (&mut sc.un_n, ne)],
            |k, lvl, [divf, un]| {
                cells_to_midpoints(mesh, &temp[k * n..(k + 1) * n], &mut lvl.w.t_edge);
                lvl.w.diagnose(
                    mesh,
                    a,
                    f,
                    &dp[k * n..(k + 1) * n],
                    &u[k * ne..(k + 1) * ne],
                );
                divergence(mesh, a, &lvl.w.flux, divf);
                // The linear part takes the normal wind of the implicit
                // step, so that a steady state of `N` stays steady.
                let u = &u[k * ne..(k + 1) * ne];
                covariant_to_cells(mesh, u, &mut lvl.w.v_tmp);
                normal_wind(mesh, u, &lvl.w.v_tmp, un);
            },
        );
        // The columns: the surface pressure tendency, the vertical mass
        // flux, the geopotential, and ω/p.
        let (lvr, dp, lam, alp, pup, divf, t) =
            (&*lv, &sc.dp, &sc.lam, &sc.alp, &sc.pup, &sc.divf, &sc.tdev);
        let ps = &s.ps;
        let phis = &*phis;
        let inv_a = 1.0 / a;
        for_chunks(
            pool,
            n,
            [
                (&mut sc.mdot, l + 1),
                (&mut sc.phi, l),
                (&mut sc.omp, l),
                (&mut sc.dpsdt, 1),
            ],
            |c0, o| {
                let [mdot, phi, omp, dps] = o;
                let mut terms = [Terms::default(); MAX_LEVELS];
                let (mut tc, mut ph, mut m, mut vgs) = (
                    [0.0; MAX_LEVELS],
                    [0.0; MAX_LEVELS],
                    [0.0; MAX_LEVELS],
                    [0.0; MAX_LEVELS],
                );
                for j in 0..dps[0].len() {
                    let i = c0 + j;
                    // The weights of the edges in `V·∇ps`.
                    let edges = &mesh.cell_edges[i];
                    let dpe: [f64; 4] = std::array::from_fn(|q| {
                        let [c1, c2] = mesh.edge_cells[edges[q] as usize];
                        let pe = 0.5 * (ps[c1 as usize] + ps[c2 as usize]);
                        mesh.div_w[i][q] * (pe - ps[i])
                    });
                    let mut total = 0.0;
                    for k in 0..l {
                        let x = k * n + i;
                        terms[k] = Terms {
                            dp: dp[x],
                            lam: lam[x],
                            alpha: alp[x],
                            up: pup[x],
                        };
                        tc[k] = t[x];
                        m[k] = divf[x];
                        total += m[k];
                        let un = &lvr[k].w.un;
                        let sum = dpe[0] * un[edges[0] as usize]
                            + dpe[1] * un[edges[1] as usize]
                            + dpe[2] * un[edges[2] as usize]
                            + dpe[3] * un[edges[3] as usize];
                        vgs[k] = sum * inv_a;
                    }
                    dps[0][j] = -total;
                    // The geopotential less that of the reference profile
                    // at the level: the part of the profile is exact.
                    let base = phis[i] - reference.phi(ps[i].ln());
                    vert.geopotential(&terms[..l], &tc[..l], base, &mut ph[..l]);
                    let mut above = 0.0;
                    mdot[0][j] = 0.0;
                    for k in 0..l {
                        phi[k][j] = ph[k];
                        omp[k][j] = vert.omega_over_p(k, &terms[k], above, m[k], vgs[k]);
                        above += m[k];
                        mdot[k + 1][j] = -vert.b[k + 1] * dps[0][j] - above;
                    }
                    mdot[l][j] = 0.0;
                }
            },
        );
        // The tendencies of the wind and the temperature.
        let lvr = &*lv;
        let (u, t) = (&s.u, &s.t);
        let mut nu_buf = std::mem::take(&mut sc.nu);
        let mut nt_buf = std::mem::take(&mut sc.nt);
        let sc_r = &*sc;
        for_levels(
            pool,
            l,
            [(&mut nu_buf, ne), (&mut nt_buf, n)],
            |k, [nu, nt]| {
                let w = &lvr[k].w;
                vorticity_term(mesh, &w.q, &w.flux_cell, nu);
                let base = k * n;
                let bern = |i: usize| w.kinetic[i] + sc_r.phi[base + i];
                let inv_a = 1.0 / a;
                let (dp, lnp, tdev) = (&sc_r.dp, &sc_r.lnp, &sc_r.tdev);
                let lower = (k + 1 < l).then(|| &sc_r.mdot[(k + 1) * n..(k + 2) * n]);
                let upper = (k > 0).then(|| &sc_r.mdot[k * n..(k + 1) * n]);
                for e in 0..ne {
                    let [c1, c2] = mesh.edge_cells[e];
                    let (c1, c2) = (c1 as usize, c2 as usize);
                    let (x1, x2) = (base + c1, base + c2);
                    let inv_d = mesh.edge_inv_dist[e] * inv_a;
                    // `-R T̄ δ ln p` of the deviation from the reference
                    // profile, whose force is in the geopotential.
                    let tbar = 0.5 * (tdev[x1] + tdev[x2]);
                    let dpbar = 0.5 * (dp[x1] + dp[x2]);
                    let inv_dp = 1.0 / dpbar;
                    let force = -R * tbar * (lnp[x2] - lnp[x1]);
                    let mut tend = nu[e] - (bern(c2) - bern(c1)) * inv_d + force * inv_d;
                    let ue = u[k * ne + e];
                    let mut adv = 0.0;
                    if let Some(md) = lower {
                        adv += 0.5 * (md[c1] + md[c2]) * (u[(k + 1) * ne + e] - ue);
                    }
                    if let Some(md) = upper {
                        adv += 0.5 * (md[c1] + md[c2]) * (ue - u[(k - 1) * ne + e]);
                    }
                    tend -= adv * (0.5 * inv_dp);
                    nu[e] = tend;
                }
                for i in 0..n {
                    let edges = &mesh.cell_edges[i];
                    let wgt = &mesh.div_w[i];
                    let mut flux = 0.0;
                    for q in 0..4 {
                        let e = edges[q] as usize;
                        flux += wgt[q] * w.flux[e] * w.t_edge[e];
                    }
                    let inv_dp = 1.0 / sc_r.dp[base + i];
                    let ti = t[base + i];
                    let hadv = (flux * inv_a - ti * sc_r.divf[base + i]) * inv_dp;
                    let mut vadv = 0.0;
                    if let Some(md) = lower {
                        vadv += md[i] * (t[base + n + i] - ti);
                    }
                    if let Some(md) = upper {
                        vadv += md[i] * (ti - t[base - n + i]);
                    }
                    nt[i] = -hadv - vadv * (0.5 * inv_dp) + KAPPA * ti * sc_r.omp[base + i];
                }
            },
        );
        sc.nu = nu_buf;
        sc.nt = nt_buf;
    }

    /// Clears the largest Courant numbers.
    pub fn reset_courant(&mut self) {
        self.courant = Courant::default();
    }

    /// Folds the Courant numbers of a step of `dt` seconds with the fluxes of
    /// the last `tendency` into `courant`.
    fn record_courant(&mut self, dt: f64) {
        let (n, ne, l) = (self.mesh.cells, self.mesh.edges, self.levels());
        let sc = &self.sc;
        let c = &mut self.courant;
        c.vertical.resize(l + 1, 0.0);
        c.dt = dt;
        for k in 1..l {
            let mut best = c.vertical[k];
            for i in 0..n {
                let thin = sc.dp[(k - 1) * n + i].min(sc.dp[k * n + i]);
                best = best.max(sc.mdot[k * n + i].abs() * dt / thin);
            }
            c.vertical[k] = best;
        }
        let inv_a = 1.0 / self.params.a;
        for k in 0..l {
            for e in 0..ne {
                let x = self.s.u[k * ne + e].abs() * dt * self.mesh.edge_inv_dist[e] * inv_a;
                c.horizontal = c.horizontal.max(x);
            }
        }
    }

    /// One step of `dt` seconds.
    pub fn step(&mut self, dt: f64) {
        if (dt - self.hist.dt).abs() > 1e-9 * dt {
            self.flush_tracers();
            self.hist.steps = 0;
            self.hist.dt = dt;
        }
        let mut lap = Lap::new();
        self.tendency();
        if self.track_courant {
            self.record_courant(dt);
        }
        lap.mark(0);
        self.slow(dt);
        lap.mark(1);
        self.implicit_step(dt, &mut lap);
        self.transport(dt, &mut lap);
        self.dissipate(dt);
        if self.phys.active {
            self.add_physics(dt);
        }
        lap.mark(7);
        // The next step writes these arrays of `sc` again in full.
        std::mem::swap(&mut self.hist.lin_u, &mut self.sc.lin_u);
        std::mem::swap(&mut self.hist.lin_t, &mut self.sc.lin_t);
        std::mem::swap(&mut self.hist.un, &mut self.sc.un_n);
        self.hist.steps += 1;
        lap.mark(8);
        for (t, x) in self.phase_time.iter_mut().zip(lap.time) {
            *t += x;
        }
    }

    /// The linear part of the tendencies of the new state and the slow
    /// terms `𝔖 = N − 𝔏`.
    fn slow(&mut self, _dt: f64) {
        let Core {
            mesh,
            vert,
            params,
            pool,
            imp,
            s,
            hist,
            sc,
            lv,
            ..
        } = self;
        let (n, ne, l) = (mesh.cells, mesh.edges, imp.l);
        let a = params.a;
        let rtr = R * imp.t_ref / imp.p_ref;
        // G is 0 at the reference pressure of the levels, near the surface
        // pressure, so that its constant part leaves no error of the solves.
        let p_zero = vert.p_ref;
        let (ps, t) = (&s.ps, &s.t);
        for_chunks(pool, n, [(&mut sc.g, l)], |c0, [g]| {
            for r in tiles(g[0].len()) {
                let cells = c0 + r.start..c0 + r.end;
                for k in 0..l {
                    let out = &mut g[k][r.clone()];
                    for (x, p) in out.iter_mut().zip(&ps[cells.clone()]) {
                        *x = rtr * (p - p_zero);
                    }
                    for j in 0..l {
                        let c = imp.gamma[k * l + j];
                        for (x, t) in out
                            .iter_mut()
                            .zip(&t[j * n + cells.start..j * n + cells.end])
                        {
                            *x += c * (t - imp.t_ref);
                        }
                    }
                }
            }
        });
        let un_n = &sc.un_n;
        for_levels(pool, l, [(&mut sc.dd, n)], |k, [d]| {
            divergence(mesh, a, &un_n[k * ne..(k + 1) * ne], d);
        });
        let lvr = &*lv;
        let (g, dd) = (&sc.g, &sc.dd);
        for_levels(
            pool,
            l,
            [(&mut sc.lin_u, ne), (&mut sc.lin_t, n)],
            |k, [lu, _]| {
                gradient(mesh, a, &g[k * n..(k + 1) * n], lu);
                for x in lu.iter_mut() {
                    *x = -*x;
                }
            },
        );
        for_chunks(pool, n, [(&mut sc.lin_t, l)], |c0, [lt]| {
            for r in tiles(lt[0].len()) {
                let cells = c0 + r.start..c0 + r.end;
                for k in 0..l {
                    let out = &mut lt[k][r.clone()];
                    out.fill(0.0);
                    for j in 0..l {
                        let c = imp.tau[k * l + j];
                        for (x, d) in out
                            .iter_mut()
                            .zip(&dd[j * n + cells.start..j * n + cells.end])
                        {
                            *x -= c * d;
                        }
                    }
                }
            }
        });
        hist.slow_u.rotate_right(1);
        hist.slow_t.rotate_right(1);
        hist.slow_f.rotate_right(1);
        let [su, _, _] = &mut hist.slow_u;
        let [st, _, _] = &mut hist.slow_t;
        let [sf, _, _] = &mut hist.slow_f;
        let (nu, nt, lin_u, lin_t, un) = (&sc.nu, &sc.nt, &sc.lin_u, &sc.lin_t, &sc.un_n);
        let flux = |k: usize, e: usize, lvr: &Vec<Level>| lvr[k].w.flux[e];
        for_levels(pool, l, [(su, ne), (st, n), (sf, ne)], |k, [su, st, sf]| {
            for e in 0..ne {
                su[e] = nu[k * ne + e] - lin_u[k * ne + e];
                sf[e] = flux(k, e, lvr) - imp.dp_ref[k] * un[k * ne + e];
            }
            for i in 0..n {
                st[i] = nt[k * n + i] - lin_t[k * n + i];
            }
        });
    }

    /// The predictor, the Helmholtz solves, and the new wind, temperature,
    /// and surface pressure.
    fn implicit_step(&mut self, dt: f64, lap: &mut Lap) {
        let Core {
            grid,
            mesh,
            vert,
            params,
            pool,
            imp,
            s,
            hist,
            sc,
            lv,
            solvers,
            ..
        } = self;
        let (n, ne, l) = (mesh.cells, mesh.edges, imp.l);
        let a = params.a;
        let rtr = R * imp.t_ref / imp.p_ref;
        // G is 0 at the reference pressure of the levels, near the surface
        // pressure, so that its constant part leaves no error of the solves.
        let p_zero = vert.p_ref;
        let slow = (hist.steps + 1).min(3);
        let trap = hist.steps < 2;
        let ws: [f64; 3] = match slow {
            1 => [1.0, 0.0, 0.0],
            2 => [1.5, -0.5, 0.0],
            _ => [23.0 / 12.0, -16.0 / 12.0, 5.0 / 12.0],
        };
        let (old, b) = if trap { (0.5, 0.5) } else { (0.25, 0.75) };
        let beta = b * dt;
        // The predictor.
        {
            let (lin_u, lin_t, un_old) = if trap {
                (&sc.lin_u, &sc.lin_t, &sc.un_n)
            } else {
                (&hist.lin_u, &hist.lin_t, &hist.un)
            };
            let (u, t) = (&s.u, &s.t);
            let (su, st, sf) = (&hist.slow_u, &hist.slow_t, &hist.slow_f);
            for_levels(
                pool,
                l,
                [(&mut sc.ustar, ne), (&mut sc.tstar, n), (&mut sc.fstar, ne)],
                |k, [us, ts, fs]| {
                    for e in 0..ne {
                        let x = k * ne + e;
                        let mut slow_u = 0.0;
                        let mut slow_f = 0.0;
                        for j in 0..3 {
                            slow_u += ws[j] * su[j][x];
                            slow_f += ws[j] * sf[j][x];
                        }
                        us[e] = u[x] + dt * (slow_u + old * lin_u[x]);
                        fs[e] = slow_f + old * imp.dp_ref[k] * un_old[x];
                    }
                    for i in 0..n {
                        let x = k * n + i;
                        let mut slow_t = 0.0;
                        for j in 0..3 {
                            slow_t += ws[j] * st[j][x];
                        }
                        ts[i] = t[x] + dt * (slow_t + old * lin_t[x]);
                    }
                },
            );
        }
        let fstar = &sc.fstar;
        for_chunks(pool, ne, [(&mut sc.fsum, 1)], |c0, o| {
            let [fsum] = o;
            for j in 0..fsum[0].len() {
                let mut sum = 0.0;
                for k in 0..l {
                    sum += fstar[k * ne + c0 + j];
                }
                fsum[0][j] = sum;
            }
        });
        divergence(mesh, a, &sc.fsum, &mut sc.divc);
        for i in 0..n {
            sc.psstar[i] = s.ps[i] - dt * sc.divc[i];
        }
        lap.mark(2);
        let (psstar, tstar) = (&sc.psstar, &sc.tstar);
        for_chunks(pool, n, [(&mut sc.gstar, l)], |c0, [g]| {
            for r in tiles(g[0].len()) {
                let cells = c0 + r.start..c0 + r.end;
                for k in 0..l {
                    let out = &mut g[k][r.clone()];
                    for (x, p) in out.iter_mut().zip(&psstar[cells.clone()]) {
                        *x = rtr * (p - p_zero);
                    }
                    for j in 0..l {
                        let c = imp.gamma[k * l + j];
                        for (x, t) in out
                            .iter_mut()
                            .zip(&tstar[j * n + cells.start..j * n + cells.end])
                        {
                            *x += c * (t - imp.t_ref);
                        }
                    }
                }
            }
        });
        let ustar = &sc.ustar;
        for_each(pool, lv, [(&mut sc.dstar, n)], |k, lvl, [d]| {
            let u = &ustar[k * ne..(k + 1) * ne];
            covariant_to_cells(mesh, u, &mut lvl.w.v);
            normal_wind(mesh, u, &lvl.w.v, &mut lvl.w.un);
            divergence(mesh, a, &lvl.w.un, d);
        });
        let (gstar, dstar) = (&sc.gstar, &sc.dstar);
        for_chunks(pool, n, [(&mut sc.rho, l)], |c0, [r]| {
            for t in tiles(r[0].len()) {
                let cells = c0 + t.start..c0 + t.end;
                for m in 0..l {
                    let out = &mut r[m][t.clone()];
                    out.fill(0.0);
                    for k in 0..l {
                        let e = imp.e_inv[m * l + k];
                        let ed = e * beta * imp.lambda[m];
                        let gk = &gstar[k * n + cells.start..k * n + cells.end];
                        let dk = &dstar[k * n + cells.start..k * n + cells.end];
                        for ((x, g), d) in out.iter_mut().zip(gk).zip(dk) {
                            *x += e * g - ed * d;
                        }
                    }
                }
            }
        });
        // The solves, one for each mode. A thread takes the next mode that
        // is not taken, so the hard modes do not wait behind each other.
        let ones = &sc.ones;
        let rho = &sc.rho;
        let imp_r = &*imp;
        let next = AtomicUsize::new(0);
        let worst = AtomicUsize::new(0);
        let modes = SyncSlice::new(&mut hist.modes);
        for_threads(pool, solvers, |_, solver| {
            loop {
                let m = next.fetch_add(1, Ordering::Relaxed);
                if m >= l {
                    break;
                }
                let c = beta * beta * imp_r.lambda[m] / (a * a);
                let tol = if m == 0 { 1e-8 } else { 1e-6 };
                // SAFETY: each mode is taken once.
                let gm = unsafe { modes.part(m * n, n) };
                let (_, it) =
                    solver.solve_gmres(grid, ones, c, ones, &rho[m * n..(m + 1) * n], gm, tol, 200);
                worst.fetch_max(it, Ordering::Relaxed);
            }
        });
        let worst = worst.into_inner();
        self.iterations = worst;
        lap.mark(3);
        // The new fields.
        let modes = &hist.modes;
        for_chunks(pool, n, [(&mut sc.gnew, l)], |c0, [g]| {
            for r in tiles(g[0].len()) {
                let cells = c0 + r.start..c0 + r.end;
                for k in 0..l {
                    let out = &mut g[k][r.clone()];
                    out.fill(0.0);
                    for m in 0..l {
                        let e = imp.e[k * l + m];
                        for (x, y) in out
                            .iter_mut()
                            .zip(&modes[m * n + cells.start..m * n + cells.end])
                        {
                            *x += e * y;
                        }
                    }
                }
            }
        });
        let (ustar, gnew, fstar) = (&sc.ustar, &sc.gnew, &sc.fstar);
        for_each(
            pool,
            lv,
            [(&mut s.u, ne), (&mut sc.dnew, n), (&mut sc.feff, ne)],
            |k, lvl, [u, d, fe]| {
                let g = &gnew[k * n..(k + 1) * n];
                let inv_a = 1.0 / a;
                for e in 0..ne {
                    let [c1, c2] = mesh.edge_cells[e];
                    let grad = (g[c2 as usize] - g[c1 as usize]) * (mesh.edge_inv_dist[e] * inv_a);
                    u[e] = ustar[k * ne + e] - beta * grad;
                }
                covariant_to_cells(mesh, u, &mut lvl.w.v);
                normal_wind(mesh, u, &lvl.w.v, &mut lvl.w.un);
                divergence(mesh, a, &lvl.w.un, d);
                for e in 0..ne {
                    fe[e] = fstar[k * ne + e] + b * imp.dp_ref[k] * lvl.w.un[e];
                }
            },
        );
        let dnew = &sc.dnew;
        for_chunks(pool, n, [(&mut s.t, l)], |c0, [t]| {
            for r in tiles(t[0].len()) {
                let cells = c0 + r.start..c0 + r.end;
                for k in 0..l {
                    let out = &mut t[k][r.clone()];
                    out.copy_from_slice(&tstar[k * n + cells.start..k * n + cells.end]);
                    for j in 0..l {
                        let c = beta * imp.tau[k * l + j];
                        for (x, d) in out
                            .iter_mut()
                            .zip(&dnew[j * n + cells.start..j * n + cells.end])
                        {
                            *x -= c * d;
                        }
                    }
                }
            }
        });
        let feff = &sc.feff;
        for_chunks(pool, ne, [(&mut sc.fsum, 1)], |c0, o| {
            let [fsum] = o;
            for j in 0..fsum[0].len() {
                let mut sum = 0.0;
                for k in 0..l {
                    sum += feff[k * ne + c0 + j];
                }
                fsum[0][j] = sum;
            }
        });
        divergence(mesh, a, &sc.fsum, &mut sc.divc);
        for i in 0..n {
            s.ps[i] -= dt * sc.divc[i];
        }
        lap.mark(4);
    }

    /// The arrays of one step, for the tests of another implementation of
    /// the core: the phases of the tendency, the slow terms, and the
    /// implicit step, run as in [`Core::step`] without the transport, the
    /// damping, and the history. Each array is level major. The state is
    /// changed: restore it with [`Core::restore`].
    #[doc(hidden)]
    pub fn probe_step(&mut self, dt: f64) -> Vec<(&'static str, Vec<f64>)> {
        if (dt - self.hist.dt).abs() > 1e-9 * dt {
            self.flush_tracers();
            self.hist.steps = 0;
            self.hist.dt = dt;
        }
        let mut out: Vec<(&'static str, Vec<f64>)> = Vec::new();
        let mut lap = Lap::new();
        self.tendency();
        let per_level = |lv: &Vec<Level>, f: &dyn Fn(&Work) -> Vec<f64>| -> Vec<f64> {
            lv.iter().flat_map(|l| f(&l.w)).collect()
        };
        let flat = |v: &[Vector]| -> Vec<f64> { v.iter().flatten().copied().collect() };
        out.push(("v", per_level(&self.lv, &|w| flat(&w.v))));
        out.push(("un_w", per_level(&self.lv, &|w| w.un.clone())));
        out.push(("flux", per_level(&self.lv, &|w| w.flux.clone())));
        out.push(("zeta", per_level(&self.lv, &|w| w.zeta.clone())));
        out.push(("q", per_level(&self.lv, &|w| w.q.clone())));
        out.push(("kinetic", per_level(&self.lv, &|w| w.kinetic.clone())));
        out.push(("t_edge", per_level(&self.lv, &|w| w.t_edge.clone())));
        out.push(("u_moved", per_level(&self.lv, &|w| w.u_moved.clone())));
        out.push(("flux_cell", per_level(&self.lv, &|w| flat(&w.flux_cell))));
        let sc = &self.sc;
        for (name, a) in [
            ("dp", &sc.dp),
            ("lam", &sc.lam),
            ("alp", &sc.alp),
            ("pup", &sc.pup),
            ("divf", &sc.divf),
            ("un_n", &sc.un_n),
            ("mdot", &sc.mdot),
            ("phi", &sc.phi),
            ("omp", &sc.omp),
            ("dpsdt", &sc.dpsdt),
            ("nu", &sc.nu),
            ("nt", &sc.nt),
        ] {
            out.push((name, a.clone()));
        }
        self.slow(dt);
        let sc = &self.sc;
        for (name, a) in [
            ("g", &sc.g),
            ("dd", &sc.dd),
            ("lin_u", &sc.lin_u),
            ("lin_t", &sc.lin_t),
            ("slow_u", &self.hist.slow_u[0]),
            ("slow_t", &self.hist.slow_t[0]),
            ("slow_f", &self.hist.slow_f[0]),
        ] {
            out.push((name, a.clone()));
        }
        self.implicit_step(dt, &mut lap);
        let sc = &self.sc;
        for (name, a) in [
            ("ustar", &sc.ustar),
            ("tstar", &sc.tstar),
            ("fstar", &sc.fstar),
            ("psstar", &sc.psstar),
            ("gstar", &sc.gstar),
            ("dstar", &sc.dstar),
            ("rho", &sc.rho),
            ("modes", &self.hist.modes),
            ("gnew", &sc.gnew),
            ("dnew", &sc.dnew),
            ("feff", &sc.feff),
            ("u_new", &self.s.u),
            ("t_new", &self.s.t),
            ("ps_new", &self.s.ps),
        ] {
            out.push((name, a.clone()));
        }
        out
    }

    /// The `∇⁴` damping, the sponge, and the heating of a step, for the
    /// tests of another implementation.
    #[doc(hidden)]
    pub fn probe_damp(&mut self, dt: f64) {
        self.dissipate(dt);
    }

    /// The steps of the core in one step of the tracers.
    fn tracer_every(&self, dt: f64) -> usize {
        match self.params.tracer_every {
            0 => {
                ((self.params.tracer_step / dt + 0.25).floor() as usize).clamp(1, MAX_TRACER_STEPS)
            }
            k => k,
        }
    }

    /// Adds the mass fluxes of the step to the fluxes of the tracers, and
    /// moves the tracers after the last step of a window.
    fn transport(&mut self, dt: f64, lap: &mut Lap) {
        let (ne, l) = (self.mesh.edges, self.levels());
        if self.hist.tr_count == 0 {
            self.hist.tr_mass.copy_from_slice(&self.sc.dp);
        }
        let feff = &self.sc.feff;
        for_levels(&self.pool, l, [(&mut self.hist.tr_flux, ne)], |k, [sum]| {
            for (x, f) in sum.iter_mut().zip(&feff[k * ne..(k + 1) * ne]) {
                *x += f;
            }
        });
        self.hist.tr_count += 1;
        if self.hist.tr_count >= self.tracer_every(dt) {
            self.move_tracers(lap);
        } else {
            lap.mark(5);
            lap.mark(6);
        }
    }

    /// Moves the tracers now with the fluxes of the steps since the last
    /// move. Call it before the code reads or changes `s.q`.
    pub fn flush_tracers(&mut self) {
        if self.hist.tr_count > 0 {
            let mut lap = Lap::new();
            self.move_tracers(&mut lap);
        }
    }

    /// The transport of `q` with the sum of the mass fluxes of the steps of
    /// the window. A step of `dt` with the sum of `count` fluxes moves the
    /// mass as `count` steps of `dt` with one flux each.
    fn move_tracers(&mut self, lap: &mut Lap) {
        let Core {
            grid,
            mesh,
            params,
            pool,
            vert,
            s,
            sc,
            hist,
            tracers,
            ..
        } = self;
        let (n, ne, l) = (mesh.cells, mesh.edges, vert.count());
        let a = params.a;
        let dt = hist.dt;
        sc.mass.copy_from_slice(&hist.tr_mass);
        let feff = &hist.tr_flux;
        for_each(
            pool,
            tracers,
            [(&mut sc.mass, n), (&mut s.q, n)],
            |k, tr, [m, q]| {
                let flux = &feff[k * ne..(k + 1) * ne];
                let c = tr.courant(mesh, a, flux, m, dt);
                let sub = ((c / TRACER_COURANT).ceil() as usize).max(1);
                for _ in 0..sub {
                    tr.step_rk3(grid, mesh, a, flux, m, q, dt / sub as f64);
                }
            },
        );
        lap.mark(5);
        for_levels(pool, l, [(&mut sc.divf, n)], |k, [d]| {
            divergence(mesh, a, &feff[k * ne..(k + 1) * ne], d);
        });
        let divf = &sc.divf;
        for_chunks(pool, n, [(&mut sc.mass, l), (&mut s.q, l)], |c0, o| {
            let [mass, q] = o;
            for j in 0..mass[0].len() {
                let i = c0 + j;
                let (mut m, mut qq, mut dv) =
                    ([0.0; MAX_LEVELS], [0.0; MAX_LEVELS], [0.0; MAX_LEVELS]);
                let mut mdot = [0.0; MAX_LEVELS + 1];
                let mut total = 0.0;
                for k in 0..l {
                    m[k] = mass[k][j];
                    qq[k] = q[k][j];
                    dv[k] = divf[k * n + i];
                    total += dv[k];
                }
                let mut cum = 0.0;
                for k in 0..l - 1 {
                    cum += dv[k];
                    mdot[k + 1] = vert.b[k + 1] * total - cum;
                }
                let mut courant: f64 = 0.0;
                for k in 0..l {
                    let flow = mdot[k].abs().max(mdot[k + 1].abs());
                    courant = courant.max(flow * dt / m[k]);
                }
                let nsub = ((courant / 0.9).ceil() as usize).max(1);
                let h = dt / nsub as f64;
                for _ in 0..nsub {
                    let mut fq = [0.0; MAX_LEVELS + 1];
                    for k in 1..l {
                        let from = if mdot[k] > 0.0 { qq[k - 1] } else { qq[k] };
                        fq[k] = mdot[k] * from;
                    }
                    for k in 0..l {
                        let mq = m[k] * qq[k] - h * (fq[k + 1] - fq[k]);
                        m[k] -= h * (mdot[k + 1] - mdot[k]);
                        qq[k] = mq / m[k];
                    }
                }
                // A negative value borrows from the level below.
                for k in 0..l {
                    if qq[k] < 0.0 {
                        if k + 1 < l {
                            qq[k + 1] += qq[k] * m[k] / m[k + 1];
                        }
                        qq[k] = 0.0;
                    }
                }
                for k in 0..l {
                    mass[k][j] = m[k];
                    q[k][j] = qq[k];
                }
            }
        });
        lap.mark(6);
        hist.tr_count = 0;
        hist.tr_flux.fill(0.0);
    }

    /// Adds the tendencies of the physics for a step of `dt`.
    fn add_physics(&mut self, dt: f64) {
        let Core {
            mesh,
            pool,
            s,
            phys,
            ..
        } = self;
        let (n, ne, l) = (mesh.cells, mesh.edges, s.t.len() / mesh.cells);
        let add = |x: &mut [f64], tend: &[f64]| {
            for (x, t) in x.iter_mut().zip(tend) {
                *x += dt * t;
            }
        };
        let (pu, pt, pq) = (&phys.u, &phys.t, &phys.q);
        for_levels(
            pool,
            l,
            [(&mut s.u, ne), (&mut s.t, n), (&mut s.q, n)],
            |k, [u, t, q]| {
                add(u, &pu[k * ne..(k + 1) * ne]);
                add(t, &pt[k * n..(k + 1) * n]);
                add(q, &pq[k * n..(k + 1) * n]);
            },
        );
    }

    /// The `∇⁴` damping of the wind and the temperature, the sponge, and the
    /// heating by the kinetic energy that they remove.
    fn dissipate(&mut self, dt: f64) {
        let Core {
            mesh,
            params,
            pool,
            s,
            damp,
            rot_w,
            nu4,
            dx_ratio,
            vert,
            reference,
            ..
        } = self;
        let (n, ne) = (mesh.cells, mesh.edges);
        // The damping of the temperature acts on the deviation from the
        // reference profile, which a level over orography crosses.
        let reference =
            reference.unwrap_or_else(|| Reference::isothermal(params.t_ref, vert.p_ref));
        let vert = &*vert;
        let ps = &s.ps;
        let a = params.a;
        let rate = params.div_factor.max(1.0) * dx_ratio.powi(4) / params.tau4;
        let nsub = ((rate * dt).ceil() as usize).max(1);
        let h = dt / nsub as f64;
        let (nu4, fdiv) = (*nu4, params.div_factor);
        let top = params.sponge.map(|t| t.max(4.0 * dt));
        let heating = params.heating;
        let vsign = &*rot_w;
        let levels = s.t.len() / n;
        for_levels_with(
            pool,
            damp,
            levels,
            [(&mut s.u, ne), (&mut s.t, n)],
            |k, d, [u, t]| {
                covariant_to_cells(mesh, u, &mut d.v);
                for i in 0..n {
                    d.ke[i] = 0.5 * dot(d.v[i], d.v[i]);
                }
                for _ in 0..nsub {
                    let Damp {
                        v, un, dc, z, e, ..
                    } = &mut *d;
                    let [e0, e1, e2, e3] = e;
                    vector_parts(mesh, vsign, a, u, v, un, dc, z, e0, e1);
                    for x in 0..ne {
                        e2[x] = e0[x] + e1[x];
                    }
                    vector_parts(mesh, vsign, a, e2, v, un, dc, z, e3, e0);
                    for x in 0..ne {
                        u[x] -= h * nu4 * (fdiv * e3[x] + e0[x]);
                    }
                    for i in 0..n {
                        d.dev[i] = t[i] - reference.t(ln_full(&vert.terms(k, ps[i])));
                    }
                    laplacian(mesh, a, &d.dev, &mut d.lap);
                    laplacian(mesh, a, &d.lap, &mut d.lap2);
                    for i in 0..n {
                        t[i] -= h * nu4 * d.lap2[i];
                    }
                }
                if let (0, Some(tau)) = (k, top) {
                    let f = 1.0 / (1.0 + dt / tau);
                    for x in u.iter_mut() {
                        *x *= f;
                    }
                }
                if heating {
                    covariant_to_cells(mesh, u, &mut d.v);
                    for i in 0..n {
                        t[i] += (d.ke[i] - 0.5 * dot(d.v[i], d.v[i])) / CP;
                    }
                }
            },
        );
    }

    /// The energy of the air, from the kinetic energy of the cell vectors.
    pub fn energy(&mut self) -> Energy {
        let (n, ne, l) = (self.mesh.cells, self.mesh.edges, self.levels());
        let dp = self.dp();
        let (mut ke, mut int, mut pot) = (0.0, 0.0, 0.0);
        for k in 0..l {
            let w = &mut self.lv[k].w;
            covariant_to_cells(&self.mesh, &self.s.u[k * ne..(k + 1) * ne], &mut w.v);
            for i in 0..n {
                let m = self.mesh.cell_area[i] * dp[k * n + i] / self.params.gravity;
                ke += m * 0.5 * dot(w.v[i], w.v[i]);
                int += m * CP * self.s.t[k * n + i];
                pot += m * self.phis[i];
            }
        }
        let area = self.params.a * self.params.a;
        Energy {
            kinetic: ke * area,
            internal: int * area,
            potential: pot * area,
            total: (ke + int + pot) * area,
        }
    }

    /// The mass of the air, `Σ A ps / g`, in kg.
    /// The full tendencies of the wind and the temperature of the state.
    pub fn tendencies(&mut self) -> (Vec<f64>, Vec<f64>) {
        self.tendency();
        (self.sc.nu.clone(), self.sc.nt.clone())
    }

    pub fn mass(&self) -> f64 {
        let area = self.params.a * self.params.a;
        neumaier(
            self.s
                .ps
                .iter()
                .zip(&self.mesh.cell_area)
                .map(|(p, a)| p * a),
        ) * area
            / self.params.gravity
    }

    /// The mass of the tracer, `Σ A δp q / g`, in kg.
    pub fn tracer_mass(&self) -> f64 {
        let (n, l) = (self.mesh.cells, self.levels());
        let dp = self.dp();
        let area = self.params.a * self.params.a;
        neumaier((0..l * n).map(|x| dp[x] * self.s.q[x] * self.mesh.cell_area[x % n])) * area
            / self.params.gravity
    }

    /// The largest wind speed of the cell vectors.
    pub fn max_wind(&mut self) -> f64 {
        let (ne, l) = (self.mesh.edges, self.levels());
        let mut best: f64 = 0.0;
        for k in 0..l {
            let w = &mut self.lv[k].w;
            covariant_to_cells(&self.mesh, &self.s.u[k * ne..(k + 1) * ne], &mut w.v);
            for v in &w.v {
                best = best.max(dot(*v, *v).sqrt());
            }
        }
        best
    }

    /// The vectors of the wind at the cells of level `k`.
    pub fn wind(&self, k: usize) -> Vec<Vector> {
        let ne = self.mesh.edges;
        let mut v = vec![[0.0; 3]; self.mesh.cells];
        covariant_to_cells(&self.mesh, &self.s.u[k * ne..(k + 1) * ne], &mut v);
        v
    }
}

fn neumaier(values: impl Iterator<Item = f64>) -> f64 {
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

/// The divergent and the rotational parts of the Laplacian of the vector
/// of a covariant wind, along each edge: `∇D` and `k × ∇ζ`.
#[allow(clippy::too_many_arguments)]
pub fn vector_parts(
    mesh: &Mesh,
    rot_w: &[f64],
    a: f64,
    u: &[f64],
    v: &mut [Vector],
    un: &mut [f64],
    dc: &mut [f64],
    z: &mut [f64],
    div_out: &mut [f64],
    rot_out: &mut [f64],
) {
    covariant_to_cells(mesh, u, v);
    normal_wind(mesh, u, v, un);
    divergence(mesh, a, un, dc);
    vorticity(mesh, a, u, z);
    let inv_a = 1.0 / a;
    for e in 0..mesh.edges {
        let [c1, c2] = mesh.edge_cells[e];
        let [v1, v2] = mesh.edge_verts[e];
        div_out[e] = (dc[c2 as usize] - dc[c1 as usize]) * (mesh.edge_inv_dist[e] * inv_a);
        rot_out[e] = (z[v2 as usize] - z[v1 as usize]) * (rot_w[e] * inv_a);
    }
}

/// `−tn · sign / length` of each edge, with the sign of [`vertex_signs`].
pub fn rot_weights(mesh: &Mesh) -> Vec<f64> {
    vertex_signs(mesh)
        .iter()
        .enumerate()
        .map(|(e, s)| -mesh.tn[e] * s / mesh.edge_len[e])
        .collect()
}

/// `+1` if the second vertex of an edge is ahead of the first along `s`.
pub fn vertex_signs(mesh: &Mesh) -> Vec<f64> {
    (0..mesh.edges)
        .map(|e| {
            let [v1, v2] = mesh.edge_verts[e];
            let d = crate::grid::sub(mesh.vert_pos[v2 as usize], mesh.vert_pos[v1 as usize]);
            dot(mesh.edge_s[e], d).signum()
        })
        .collect()
}

/// The `∇⁴` damping of one level of covariant wind for a step of `dt`, with
/// the coefficient of the core: `ν₄ = Δx̄⁴ / (64 τ₄)`, and `div_factor`
/// times that on the divergence.
pub fn damp_wind(mesh: &Mesh, a: f64, tau4: f64, div_factor: f64, u: &mut [f64], dt: f64) {
    let ne = mesh.edges;
    let dist = &mesh.edge_dist;
    let mean = dist.iter().sum::<f64>() / dist.len() as f64;
    let min = dist.iter().cloned().fold(f64::INFINITY, f64::min);
    let nu4 = (a * mean).powi(4) / (64.0 * tau4);
    let nsub = ((div_factor.max(1.0) * (mean / min).powi(4) * dt / tau4).ceil() as usize).max(1);
    let h = dt / nsub as f64;
    let vsign = rot_weights(mesh);
    let mut v = vec![[0.0; 3]; mesh.cells];
    let (mut un, mut dc, mut z) = (
        vec![0.0; ne],
        vec![0.0; mesh.cells],
        vec![0.0; mesh.vertices],
    );
    let [mut e0, mut e1, mut e2, mut e3] = [(); 4].map(|_| vec![0.0; ne]);
    for _ in 0..nsub {
        vector_parts(
            mesh, &vsign, a, u, &mut v, &mut un, &mut dc, &mut z, &mut e0, &mut e1,
        );
        for x in 0..ne {
            e2[x] = e0[x] + e1[x];
        }
        vector_parts(
            mesh, &vsign, a, &e2, &mut v, &mut un, &mut dc, &mut z, &mut e3, &mut e0,
        );
        for x in 0..ne {
            u[x] -= h * nu4 * (div_factor * e3[x] + e0[x]);
        }
    }
}

/// The Laplacian of a cell field.
pub fn laplacian(mesh: &Mesh, a: f64, t: &[f64], out: &mut [f64]) {
    let inv_a2 = 1.0 / (a * a);
    for (i, out) in out.iter_mut().enumerate() {
        let (nb, w, ti) = (&mesh.cell_nbr[i], &mesh.lap_w[i], t[i]);
        let sum = w[0] * (t[nb[0] as usize] - ti)
            + w[1] * (t[nb[1] as usize] - ti)
            + w[2] * (t[nb[2] as usize] - ti)
            + w[3] * (t[nb[3] as usize] - ti);
        *out = sum * (mesh.cell_inv_area[i] * inv_a2);
    }
}
