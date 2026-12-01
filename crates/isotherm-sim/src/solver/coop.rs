//! The GMRES solve of [`Solver`] on the threads of a pool, all in one job.
//! The threads cut each vector of the finest grids into the same ranges
//! and meet at a barrier between two steps that read cells of other
//! ranges. Each cell has the same arithmetic as in [`Solver::solve_gmres`]
//! and the dot products add fixed blocks in order, so the result does not
//! depend on the number of threads.
//!
//! The operator must be the unit one, `x − c ∇²x`. The coarse grids use it
//! too, where the restriction of `diag` and `w` differs from 1 by rounding. The grids from the
//! `par`-th down are small, so thread 0 solves them alone with the V-cycle
//! of [`Solver`] while the others wait.

use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{Bicgstab, Krylov, Level, OMEGA, RESTART, Solver, Start, prolong_cell};
use crate::grid::Grid;
use crate::ops::Stencil;

/// The cells of one block of a dot product.
const BLOCK: usize = 256;
/// The finest grids that all the threads work on.
const PARALLEL_LEVELS: usize = 2;

/// A barrier of threads that spin, and yield after a while.
pub struct SpinBarrier {
    threads: usize,
    count: AtomicUsize,
    generation: AtomicUsize,
}

impl SpinBarrier {
    pub fn new(threads: usize) -> SpinBarrier {
        SpinBarrier {
            threads: threads.max(1),
            count: AtomicUsize::new(0),
            generation: AtomicUsize::new(0),
        }
    }

    pub fn wait(&self) {
        if self.threads == 1 {
            return;
        }
        let seen = self.generation.load(Ordering::Acquire);
        if self.count.fetch_add(1, Ordering::AcqRel) + 1 == self.threads {
            self.count.store(0, Ordering::Relaxed);
            self.generation.fetch_add(1, Ordering::Release);
        } else {
            let mut spins = 0_u32;
            while self.generation.load(Ordering::Acquire) == seen {
                if spins < 2000 {
                    spins += 1;
                    std::hint::spin_loop();
                } else {
                    std::thread::yield_now();
                }
            }
        }
    }
}

/// The items `[0, count)` of thread `t`, in one range.
fn range(count: usize, threads: usize, t: usize) -> Range<usize> {
    let per = count.div_ceil(threads);
    (t * per).min(count)..((t + 1) * per).min(count)
}

/// A solver whose GMRES runs on `threads` threads.
pub struct CoopSolver {
    threads: usize,
    barrier: SpinBarrier,
    /// Two sets of the partial sums of the blocks of a dot product.
    partial: Vec<f64>,
    /// The four fine cells of each cell of the grids 1 to `par`, in the
    /// order of the fine cells.
    children: Vec<Vec<[u32; 4]>>,
    par: usize,
}

impl CoopSolver {
    /// The tables for the solves of `solver` on `threads` threads.
    pub fn new(solver: &Solver, threads: usize) -> CoopSolver {
        let threads = threads.max(1);
        let par = PARALLEL_LEVELS.min(solver.levels.len() - 1);
        let mut children = vec![Vec::new()];
        for d in 1..=par {
            let maps = &solver.levels[d].maps;
            let mut list = vec![[u32::MAX; 4]; solver.levels[d].x.len()];
            let mut used = vec![0_usize; list.len()];
            for (j, &p) in maps.parent.iter().enumerate() {
                let p = p as usize;
                list[p][used[p]] = j as u32;
                used[p] += 1;
            }
            children.push(list);
        }
        let n = solver.levels[0].x.len();
        let blocks = n.div_ceil(BLOCK).max(threads);
        CoopSolver {
            threads,
            barrier: SpinBarrier::new(threads),
            partial: vec![0.0; 2 * blocks],
            children,
            par,
        }
    }

    /// Prepares a solve of `diag·x − c ∇²(w·x) = b` from the guess `x`, with
    /// the threads of [`CoopJob::run`]. `diag` and `w` are 1 in each cell.
    /// The solver and the slices stay in use until each thread has returned
    /// from `run`.
    #[allow(clippy::too_many_arguments)]
    pub fn job(
        &mut self,
        s: &mut Solver,
        grid: &Grid,
        diag: &[f64],
        c: f64,
        w: &[f64],
        b: &[f64],
        x: &mut [f64],
        tolerance: f64,
        max_iterations: usize,
    ) -> CoopJob {
        let n = b.len();
        let same = s.restricted && s.levels[0].diag == diag && s.levels[0].w == w;
        s.levels[0].diag.copy_from_slice(diag);
        s.levels[0].w.copy_from_slice(w);
        Solver::prepare(&mut s.levels, c, same);
        s.restricted = true;
        assert!(
            s.levels[0].unit,
            "the cooperative solve takes the unit operator"
        );
        s.krylov.fit(n);
        let par = self.par;
        let lv = (0..=par)
            .map(|d| {
                let l = &mut s.levels[d];
                LevelPtrs {
                    n: l.x.len(),
                    x: l.x.as_mut_ptr(),
                    r: l.r.as_mut_ptr(),
                    b: l.b.as_mut_ptr(),
                    inv: l.inv.as_ptr(),
                    stencil: std::sync::Arc::as_ptr(&l.stencil),
                    fine_area: l.maps.fine_area.as_ptr(),
                    area: l.maps.area.as_ptr(),
                }
            })
            .collect();
        let Krylov {
            weighted: _,
            ax: _,
            v,
            basis,
            zs,
        } = &mut s.krylov;
        CoopJob {
            threads: self.threads,
            barrier: &self.barrier,
            partial: self.partial.as_mut_ptr(),
            stride: self.partial.len() / 2,
            n,
            blocks: n.div_ceil(BLOCK),
            lv,
            par,
            face_n: grid.n(),
            levels: s.levels.as_mut_ptr(),
            nlevels: s.levels.len(),
            coarsest: &mut s.coarsest,
            children: self.children.as_ptr(),
            v: v.as_mut_ptr(),
            basis: basis.iter_mut().map(|v| v.as_mut_ptr()).collect(),
            zs: zs.iter_mut().map(|v| v.as_mut_ptr()).collect(),
            b: b.as_ptr(),
            x: x.as_mut_ptr(),
            c,
            tolerance,
            max_iterations,
        }
    }

    pub fn threads(&self) -> usize {
        self.threads
    }
}

struct LevelPtrs {
    n: usize,
    x: *mut f64,
    r: *mut f64,
    b: *mut f64,
    inv: *const f64,
    stencil: *const Stencil,
    fine_area: *const f64,
    area: *const f64,
}

/// One solve. Each thread of the pool calls [`CoopJob::run`] with its own
/// number.
pub struct CoopJob {
    threads: usize,
    barrier: *const SpinBarrier,
    partial: *mut f64,
    stride: usize,
    n: usize,
    blocks: usize,
    lv: Vec<LevelPtrs>,
    par: usize,
    face_n: usize,
    levels: *mut Level,
    nlevels: usize,
    coarsest: *mut Bicgstab,
    children: *const Vec<[u32; 4]>,
    v: *mut f64,
    basis: Vec<*mut f64>,
    zs: Vec<*mut f64>,
    b: *const f64,
    x: *mut f64,
    c: f64,
    tolerance: f64,
    max_iterations: usize,
}

// SAFETY: the threads write disjoint ranges between two barriers.
unsafe impl Sync for CoopJob {}
unsafe impl Send for CoopJob {}

/// What a thread keeps between the steps.
struct Ctx {
    t: usize,
    slot: usize,
}

fn view<'a>(p: *const f64, n: usize) -> &'a [f64] {
    // SAFETY: no thread writes the cells that a reader reads in the same
    // step.
    unsafe { std::slice::from_raw_parts(p, n) }
}

impl CoopJob {
    fn wait(&self) {
        // SAFETY: the solver outlives the job.
        unsafe { (*self.barrier).wait() }
    }

    /// The cells of level `d` of thread `t`.
    fn cells(&self, d: usize, t: usize) -> Range<usize> {
        if d == 0 {
            let r = range(self.blocks, self.threads, t);
            (r.start * BLOCK).min(self.n)..(r.end * BLOCK).min(self.n)
        } else {
            range(self.lv[d].n, self.threads, t)
        }
    }

    /// The dot product of two vectors of level 0, with the partial sums of
    /// the blocks added in order.
    fn pdot(&self, ctx: &mut Ctx, a: *const f64, b: *const f64) -> f64 {
        let off = (ctx.slot & 1) * self.stride;
        ctx.slot += 1;
        let (a, b) = (view(a, self.n), view(b, self.n));
        for blk in range(self.blocks, self.threads, ctx.t) {
            let (s, e) = (blk * BLOCK, ((blk + 1) * BLOCK).min(self.n));
            let mut sum = 0.0;
            for i in s..e {
                sum += a[i] * b[i];
            }
            unsafe { *self.partial.add(off + blk) = sum };
        }
        self.wait();
        let mut total = 0.0;
        for blk in 0..self.blocks {
            total += unsafe { *self.partial.add(off + blk) };
        }
        total
    }

    /// One weighted Jacobi sweep of level `d` from `src` to `dst` in the
    /// cells `r`.
    fn sweep(&self, d: usize, src: *const f64, dst: *mut f64, r: Range<usize>) {
        let l = &self.lv[d];
        let (stencil, inv) = unsafe { (&*l.stencil, view(l.inv, l.n)) };
        let (q, b) = (view(src, l.n), view(l.b, l.n));
        for i in r {
            let res = b[i] - stencil.shifted_row(i, q, self.c);
            unsafe { *dst.add(i) = q[i] + OMEGA * inv[i] * res };
        }
    }

    /// The V-cycle from level `d`, with the right side in `b` of the level,
    /// from zero. Returns the buffer that holds the result.
    fn cycle(&self, ctx: &mut Ctx, d: usize) -> *mut f64 {
        let t = ctx.t;
        let l = &self.lv[d];
        if d == self.par {
            // The grids from here down, on thread 0.
            self.wait();
            if t == 0 {
                // SAFETY: the other threads wait at the barrier below.
                let rest =
                    unsafe { std::slice::from_raw_parts_mut(self.levels.add(d), self.nlevels - d) };
                rest[0].x.fill(0.0);
                Solver::cycle(
                    rest,
                    self.face_n >> d,
                    self.c,
                    unsafe { &mut *self.coarsest },
                    Start::Zero,
                );
            }
            self.wait();
            return l.x;
        }
        let r = self.cells(d, t);
        let (x, alt) = (l.x, l.r);
        let (inv, b) = (view(l.inv, l.n), view(l.b, l.n));
        for i in r.clone() {
            unsafe { *x.add(i) = 0.0 + OMEGA * inv[i] * b[i] };
        }
        self.wait();
        self.sweep(d, x, alt, r.clone());
        self.wait();
        let cur = alt;
        // The residual of the grid, restricted to the grid below.
        let (stencil, q) = (unsafe { &*l.stencil }, view(cur, l.n));
        let lo = &self.lv[d + 1];
        let children = unsafe { &*self.children.add(d + 1) };
        let (fine_area, area) = (view(lo.fine_area, l.n), view(lo.area, lo.n));
        for cc in self.cells(d + 1, t) {
            let mut sum = 0.0;
            for &j in &children[cc] {
                let j = j as usize;
                let res = b[j] - stencil.shifted_row(j, q, self.c);
                sum += fine_area[j] * res;
            }
            unsafe { *lo.b.add(cc) = sum / area[cc] };
        }
        let below = self.cycle(ctx, d + 1);
        // The coarse correction.
        let nc = self.face_n >> d;
        let maps = unsafe { &(*self.levels.add(d + 1)).maps };
        let coarse = view(below, lo.n);
        let fine = cur;
        for i in r.clone() {
            let add = prolong_cell(nc, maps, coarse, i);
            unsafe { *fine.add(i) += add };
        }
        self.wait();
        self.sweep(d, cur, x, r.clone());
        self.wait();
        self.sweep(d, x, cur, r);
        self.wait();
        cur
    }

    /// Runs the solve on thread `t`. Returns the relative residual and the
    /// number of iterations, the same on each thread.
    #[allow(clippy::needless_range_loop)]
    pub fn run(&self, t: usize) -> (f64, usize) {
        let mut ctx = Ctx { t, slot: 0 };
        let (n, c) = (self.n, self.c);
        let r0 = self.cells(0, t);
        let size = self.pdot(&mut ctx, self.b, self.b).sqrt();
        let x = self.x;
        if size == 0.0 {
            for i in r0 {
                unsafe { *x.add(i) = 0.0 };
            }
            self.wait();
            return (0.0, 0);
        }
        let l0 = &self.lv[0];
        let stencil = unsafe { &*l0.stencil };
        let b = view(self.b, n);
        let mut h = [[0.0; RESTART + 1]; RESTART];
        let (mut cs, mut sn, mut g) = ([0.0; RESTART], [0.0; RESTART], [0.0; RESTART + 1]);
        let mut iterations = 0;
        let mut residual;
        loop {
            let q = view(x, n);
            for i in r0.clone() {
                let ax = stencil.shifted_row(i, q, c);
                unsafe { *self.basis[0].add(i) = b[i] - ax };
            }
            let beta = self.pdot(&mut ctx, self.basis[0], self.basis[0]).sqrt();
            residual = beta / size;
            if residual < self.tolerance || iterations >= self.max_iterations {
                break;
            }
            for i in r0.clone() {
                unsafe { *self.basis[0].add(i) /= beta };
            }
            g.fill(0.0);
            g[0] = beta;
            let mut used = 0;
            for j in 0..RESTART {
                if iterations >= self.max_iterations {
                    break;
                }
                iterations += 1;
                for i in r0.clone() {
                    unsafe { *l0.b.add(i) = *self.basis[j].add(i) };
                }
                let result = self.cycle(&mut ctx, 0);
                // The result is the direction, or the vector itself if it
                // has a value that is not finite (flexible GMRES).
                let finite = (r0.clone()).all(|i| unsafe { *result.add(i) }.is_finite());
                let off = (ctx.slot & 1) * self.stride;
                ctx.slot += 1;
                unsafe { *self.partial.add(off + t) = if finite { 1.0 } else { 0.0 } };
                self.wait();
                let all = (0..self.threads).all(|k| unsafe { *self.partial.add(off + k) } == 1.0);
                for i in r0.clone() {
                    unsafe {
                        *self.zs[j].add(i) = if all {
                            *result.add(i)
                        } else {
                            *self.basis[j].add(i)
                        };
                    }
                }
                self.wait();
                let zq = view(self.zs[j], n);
                for i in r0.clone() {
                    unsafe { *self.v.add(i) = stencil.shifted_row(i, zq, c) };
                }
                // Modified Gram-Schmidt.
                for k in 0..=j {
                    h[j][k] = self.pdot(&mut ctx, self.v, self.basis[k]);
                    for i in r0.clone() {
                        unsafe { *self.v.add(i) -= h[j][k] * *self.basis[k].add(i) };
                    }
                }
                h[j][j + 1] = self.pdot(&mut ctx, self.v, self.v).sqrt();
                for i in r0.clone() {
                    unsafe {
                        *self.basis[j + 1].add(i) = if h[j][j + 1] > 0.0 {
                            *self.v.add(i) / h[j][j + 1]
                        } else {
                            0.0
                        };
                    }
                }
                for k in 0..j {
                    let (a, bb) = (h[j][k], h[j][k + 1]);
                    h[j][k] = cs[k] * a + sn[k] * bb;
                    h[j][k + 1] = -sn[k] * a + cs[k] * bb;
                }
                let (a, bb) = (h[j][j], h[j][j + 1]);
                let r = a.hypot(bb);
                (cs[j], sn[j]) = if r > 0.0 { (a / r, bb / r) } else { (1.0, 0.0) };
                h[j][j] = r;
                h[j][j + 1] = 0.0;
                g[j + 1] = -sn[j] * g[j];
                g[j] *= cs[j];
                used = j + 1;
                if g[j + 1].abs() / size < self.tolerance || h[j][j] == 0.0 {
                    break;
                }
            }
            let mut yv = [0.0; RESTART];
            for k in (0..used).rev() {
                let mut sum = g[k];
                for l in k + 1..used {
                    sum -= h[l][k] * yv[l];
                }
                yv[k] = if h[k][k] != 0.0 { sum / h[k][k] } else { 0.0 };
            }
            for k in 0..used {
                for i in r0.clone() {
                    unsafe { *x.add(i) += yv[k] * *self.zs[k].add(i) };
                }
            }
            self.wait();
            if used == 0 {
                break;
            }
        }
        (residual, iterations)
    }
}
