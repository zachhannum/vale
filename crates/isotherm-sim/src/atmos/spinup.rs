//! The spin-up of the atmosphere (PLAN 7.1): each column goes to a
//! radiative-convective state at rest over its fixed surface, the air at rest
//! starts with the columns, their contrast scaled down on a slow rotator, and
//! then the atmosphere runs with the surface fixed.

use super::atmosphere::{Atmosphere, Work, range};
use super::{BANDS, ColumnIn, ColumnState, TILES, step_column};
use crate::coupling::SurfaceBlocks;
use crate::dycore::parallel::SyncSlice;
use crate::dycore::vertical::ln_full;
use crate::model::saturation;
use crate::setup::Setup;

/// The days of the columns alone and of the atmosphere with a fixed surface.
pub const COLUMN_DAYS: f64 = 30.0;
pub const FIXED_DAYS: f64 = 60.0;

/// The step of the columns, in s.
const COLUMN_STEP: f64 = 3600.0;

/// The humidity of the first guess: a relative humidity that falls from 0.8
/// at the ground to 0 at `σ = 0.1`, a floor of 3 mg/kg for the stratosphere,
/// and the cap at saturation.
pub fn initial_humidity(t: f64, p: f64, p_s: f64) -> f64 {
    let rh = (0.8 * (p / p_s - 0.1) / 0.9).max(0.0);
    let qs = saturation(t, p).0;
    (rh * qs).max(STRATOSPHERE_Q).min(qs)
}

/// The water vapor of the stratosphere, in kg/kg.
pub const STRATOSPHERE_Q: f64 = 3.0e-6;

/// The rotation rate of the Earth, in rad/s.
const EARTH_OMEGA: f64 = 7.292e-5;

impl Atmosphere {
    /// Rest with a radiative-convective column in each cell, then 60 days
    /// with the surface fixed.
    pub fn spin_up(&mut self, setup: &Setup, surface: &SurfaceBlocks) {
        self.spin_up_days(setup, surface, COLUMN_DAYS, FIXED_DAYS);
    }

    pub fn spin_up_days(
        &mut self,
        setup: &Setup,
        surface: &SurfaceBlocks,
        column_days: f64,
        fixed_days: f64,
    ) {
        self.rest_columns(setup, surface, column_days);
        let seen = self.spin_up_surface(setup, surface);
        let steps = (fixed_days * 86_400.0 / setup.dt).round() as usize;
        for _ in 0..steps {
            self.step(setup, &seen, setup.dt);
        }
    }

    /// The share of the contrast that the start of the air keeps,
    /// `Ω / Ω_Earth`, at most 1.
    pub fn contrast_share(setup: &Setup) -> f64 {
        (setup.omega.abs() / EARTH_OMEGA).min(1.0)
    }

    /// The surface that the air sees during the spin-up: the temperature of
    /// each tile has its difference from the area mean scaled by the share of
    /// the contrast, as the air does. A local balance with no transport, such
    /// as a sea at 399 K under a fixed sun, would boil the air of a world
    /// that turns slowly. Our own construction.
    pub fn spin_up_surface(&self, setup: &Setup, surface: &SurfaceBlocks) -> SurfaceBlocks {
        let mut seen = surface.clone();
        let share = Self::contrast_share(setup);
        if share < 1.0 {
            seen.scale_contrast(share, &self.core.mesh.cell_area);
        }
        seen
    }

    /// Puts the air at rest in the radiative-convective states of the columns
    /// over their fixed surfaces, with the contrast of each level scaled
    /// down on a world that turns slower than the Earth.
    pub fn rest_columns(&mut self, setup: &Setup, surface: &SurfaceBlocks, days: f64) {
        let surface = &self.spin_up_surface(setup, surface);
        let (n, l) = (self.cells, self.l);
        let mut new_t = vec![0.0; n * l];
        let mut new_q = vec![0.0; n * l];
        let tau: Vec<f64> = match &self.dry_tau {
            Some(v) => v.clone(),
            None => vec![setup.dry_tau; n],
        };
        let steps = (days * 86_400.0 / COLUMN_STEP).round() as usize;
        // The columns have no transport, so each gets the mean of a day at
        // the start, not the one-sided light of a step on a slow world.
        let start = setup.sky.sun_at(0.0);
        let s0 = setup.sky.s_star * start.distance_factor;
        let daily: Vec<[f64; BANDS]> = (0..n)
            .map(|i| {
                let (lat, _) = crate::dycore::cases::lat_lon(self.core.mesh.cell_center[i]);
                let q = self
                    .rest_insolation
                    .unwrap_or_else(|| crate::daily_mean_insolation(s0, lat, start.declination));
                [q * setup.visible, q * (1.0 - setup.visible)]
            })
            .collect();
        {
            let Atmosphere {
                core,
                cols,
                work,
                phys,
                oro_a1,
                ..
            } = self;
            let core: &crate::dycore::step::Core = core;
            let pool = core.pool();
            let threads = pool.threads();
            let cols_s = SyncSlice::new(cols);
            let work_s = SyncSlice::new(work);
            let nt = SyncSlice::new(&mut new_t);
            let nq = SyncSlice::new(&mut new_q);
            let phys: &super::Physics = phys;
            pool.run(&|t| {
                // SAFETY: each thread has its own buffer and its own cells.
                let w: &mut Work = unsafe { &mut work_s.part(t, 1)[0] };
                for i in range(n, threads, t) {
                    let col = unsafe { &mut cols_s.part(i, 1)[0] };
                    for tile in 0..TILES {
                        col.tiles[tile] = surface.tile(i, tile);
                    }
                    let ps = core.s.ps[i];
                    for k in 0..=l {
                        w.p_half[k] = core.vert.half(k, ps);
                    }
                    let t_s: f64 = col.tiles.iter().map(|t| t.share * t.t_s).sum();
                    for k in 0..l {
                        w.p_full[k] = 0.5 * (w.p_half[k] + w.p_half[k + 1]);
                        w.t[k] = (t_s * (w.p_full[k] / ps).powf(0.19)).max(210.0);
                        w.q[k] = initial_humidity(w.t[k], w.p_full[k], ps);
                        w.u[k] = 0.0;
                        w.v[k] = 0.0;
                    }
                    col.cache.valid = false;
                    let tiles0 = col.tiles;
                    for s in 0..steps {
                        let x = ColumnIn {
                            phys,
                            p_half: &w.p_half,
                            p_full: &w.p_full,
                            phi_s: core.phis[i],
                            oro_a1: oro_a1[i],
                            insolation: daily[i],
                            dry_tau: tau[i],
                            dt: COLUMN_STEP,
                            update_radiation: s % 3 == 0,
                        };
                        col.tiles = tiles0;
                        let mut st = ColumnState {
                            t: &mut w.t,
                            q: &mut w.q,
                            u: &mut w.u,
                            v: &mut w.v,
                            tiles: &mut col.tiles,
                        };
                        step_column(&x, &mut st, &mut col.cache, &mut w.scratch, &mut w.out);
                        w.u.fill(0.0);
                        w.v.fill(0.0);
                    }
                    col.tiles = tiles0;
                    for k in 0..l {
                        unsafe {
                            nt.part(k * n + i, 1)[0] = w.t[k];
                            nq.part(k * n + i, 1)[0] = w.q[k];
                        }
                    }
                }
            });
        }
        // On each level, the air starts with the mean of the columns plus
        // their contrast times `Ω / Ω_Earth`, at most 1. A balanced wind grows
        // with the contrast over `f`, so each world starts with about the
        // winds of the Earth. The columns of a slow or locked world differ by
        // up to 200 K between the day side and the night side, and from rest
        // the core turns that contrast into winds of 400 m/s at the top in
        // hours. With the surface fixed, the physics builds the contrast again
        // at the pace of the heating. Our own construction.
        let share = Self::contrast_share(setup);
        let area = &self.core.mesh.cell_area;
        let total: f64 = area.iter().sum();
        for k in (0..l).filter(|_| share < 1.0) {
            let mean = |x: &[f64]| x.iter().zip(area).map(|(x, a)| x * a).sum::<f64>() / total;
            let t = mean(&new_t[k * n..(k + 1) * n]);
            let q = mean(&new_q[k * n..(k + 1) * n]);
            for i in 0..n {
                let j = k * n + i;
                new_t[j] = t + share * (new_t[j] - t);
                let ps = self.core.s.ps[i];
                let p = ln_full(&self.core.vert.terms(k, ps)).exp();
                new_q[j] = (q + share * (new_q[j] - q)).min(initial_humidity(new_t[j], p, ps));
            }
        }
        self.core.s.t.copy_from_slice(&new_t);
        self.core.s.q.copy_from_slice(&new_q);
        self.core.s.u.fill(0.0);
        // A small wave of wavenumber 5 lets the free air leave symmetry.
        if self.perturbation != 0.0 {
            for k in 0..l {
                for i in 0..n {
                    let (lat, lon) = crate::dycore::cases::lat_lon(self.core.mesh.cell_center[i]);
                    self.core.s.t[k * n + i] += self.perturbation * (5.0 * lon).sin() * lat.cos();
                }
            }
        }
        self.since_radiation = f64::INFINITY;
        self.n_prev = 0;
    }
}
