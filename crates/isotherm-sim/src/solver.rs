//! The linear solve of the implicit step: `diag·x − c ∇²(w·x) = b` on the
//! unit sphere. The operator is not symmetric, because `w` varies and the
//! Laplacian has the correction for cells that are not in line.
//!
//! A geometric multigrid solves the system in V-cycles (Briggs, Henson, and
//! McCormick 2000). A coarse cell is a block of 2 by 2 cells of the finer
//! grid, so the grids halve the face size down to [`COARSEST`]. Each grid has
//! its own Laplacian. Weighted Jacobi sweeps smooth the error, and BiCGSTAB
//! (van der Vorst 1992) with a Jacobi preconditioner solves the coarsest
//! grid.

use std::sync::Arc;

use crate::grid::Grid;
use crate::ops::Stencil;

/// The largest number of V-cycles of one solve.
pub const MAX_CYCLES: usize = 50;
/// The residual, relative to `b`, where a solve stops.
pub const TOLERANCE: f64 = 1e-8;
/// The largest number of iterations of a BiCGSTAB solve.
pub const MAX_ITERATIONS: usize = 5000;
/// The face size of the coarsest grid, or the smallest face size that
/// halves no further.
pub const COARSEST: usize = 4;
/// The Jacobi sweeps before and after the coarse correction.
pub const SWEEPS: usize = 2;
/// The weight of a Jacobi sweep.
pub const OMEGA: f64 = 0.8;

/// The f64 buffers of each grid of the solver for each cell: the diagonal,
/// `w`, the inverse of the diagonal of the operator, `x`, `b`, the residual,
/// and `w·x`.
pub const F64_PER_CELL: usize = 7;
/// The f64 buffers of [`Bicgstab`] for each cell.
const BICGSTAB_F64_PER_CELL: usize = 11;

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// `out = diag·x − c ∇²(w·x)`.
fn apply(
    stencil: &Stencil,
    diag: &[f64],
    c: f64,
    w: &[f64],
    x: &[f64],
    weighted: &mut [f64],
    out: &mut [f64],
) {
    for ((o, &wi), &xi) in weighted.iter_mut().zip(w).zip(x) {
        *o = wi * xi;
    }
    stencil.apply(weighted, out);
    for ((o, &d), &xi) in out.iter_mut().zip(diag).zip(x) {
        *o = d * xi - c * *o;
    }
}

/// The face sizes of the grids of a solver at face size `n`, from fine to
/// coarse.
pub fn face_sizes(n: usize) -> Vec<usize> {
    let mut sizes = vec![n];
    let mut n = n;
    while n > COARSEST && n.is_multiple_of(2) {
        n /= 2;
        sizes.push(n);
    }
    sizes
}

/// The buffers of one grid of the multigrid.
struct Level {
    stencil: Arc<Stencil>,
    /// Smooth with the sums of the absolute values of the rows in place of
    /// the diagonal, so that the sweeps do not grow the error of an operator
    /// that is mostly skew.
    l1: bool,
    /// The tables of the coarse levels. Empty on the finest grid.
    maps: Arc<Maps>,
    diag: Vec<f64>,
    w: Vec<f64>,
    inv: Vec<f64>,
    x: Vec<f64>,
    b: Vec<f64>,
    r: Vec<f64>,
    weighted: Vec<f64>,
    /// `diag` and `w` are 1 in each cell, so the operator is `1 − c ∇²`.
    unit: bool,
}

/// The tables of a coarse grid for the transfers between it and the grid
/// above it.
#[derive(Default)]
struct Maps {
    /// The cell at the diagonal of each corner of each cell, in the order
    /// −x−y, +x−y, −x+y, +x+y, or `u32::MAX` at a corner of the cube.
    diagonal: Vec<[u32; 4]>,
    /// The neighbors of each cell: −x, +x, −y, +y.
    neighbor: Vec<[u32; 4]>,
    /// The area of each cell.
    area: Vec<f64>,
    /// The coarse cell of each cell of the grid above, and its area.
    parent: Vec<u32>,
    fine_area: Vec<f64>,
}

impl Maps {
    fn new(grid: &Grid, fine: &Grid) -> Maps {
        let n = grid.len();
        let nf = fine.n();
        let mut parent = vec![0; fine.len()];
        for face in 0..crate::grid::FACES {
            for y in 0..nf {
                for x in 0..nf {
                    parent[fine.index(face, x, y)] = grid.index(face, x / 2, y / 2) as u32;
                }
            }
        }
        Maps {
            diagonal: (0..n).map(|i| diagonals(grid, i)).collect(),
            neighbor: (0..n)
                .map(|i| std::array::from_fn(|k| grid.edges(i)[k].neighbor))
                .collect(),
            area: (0..n).map(|i| grid.area(i)).collect(),
            parent,
            fine_area: (0..fine.len()).map(|i| fine.area(i)).collect(),
        }
    }

    fn heap_bytes(&self) -> u64 {
        ((self.diagonal.capacity() + self.neighbor.capacity()) * size_of::<[u32; 4]>()
            + (self.area.capacity() + self.fine_area.capacity()) * 8
            + self.parent.capacity() * 4) as u64
    }
}

impl Level {
    /// A level on `grid`, below the grid `fine` unless it is the finest.
    fn new(grid: &Grid, fine: Option<&Grid>, stencil: Stencil, l1: bool) -> Level {
        let n = grid.len();
        let maps = Arc::new(fine.map(|f| Maps::new(grid, f)).unwrap_or_default());
        Level {
            stencil: Arc::new(stencil),
            l1,
            maps,
            diag: vec![0.0; n],
            w: vec![0.0; n],
            inv: vec![0.0; n],
            x: vec![0.0; n],
            b: vec![0.0; n],
            r: vec![0.0; n],
            weighted: vec![0.0; n],
            unit: false,
        }
    }

    fn heap_bytes(&self) -> u64 {
        let f64s = [
            &self.diag,
            &self.w,
            &self.inv,
            &self.x,
            &self.b,
            &self.r,
            &self.weighted,
        ]
        .iter()
        .map(|v| v.capacity())
        .sum::<usize>();
        (f64s * 8) as u64 + self.maps.heap_bytes() + self.stencil.heap_bytes()
    }

    /// `r = b − A x`.
    fn residual(&mut self, c: f64) {
        if self.unit {
            self.stencil.apply_shifted(&self.x, c, &mut self.r);
        } else {
            apply(
                &self.stencil,
                &self.diag,
                c,
                &self.w,
                &self.x,
                &mut self.weighted,
                &mut self.r,
            );
        }
        for (r, &b) in self.r.iter_mut().zip(&self.b) {
            *r = b - *r;
        }
    }

    /// One weighted Jacobi sweep. `fresh`: the residual is up to date.
    fn relax(&mut self, c: f64, fresh: bool) {
        if !fresh {
            self.residual(c);
        }
        for ((x, &r), &inv) in self.x.iter_mut().zip(&self.r).zip(&self.inv) {
            *x += OMEGA * inv * r;
        }
    }
}

/// The mean of the four fine cells of each coarse cell, weighted by area.
pub(crate) fn restrict(fine_grid: &Grid, coarse_grid: &Grid, fine: &[f64], coarse: &mut [f64]) {
    let n = fine_grid.n();
    coarse.fill(0.0);
    for face in 0..crate::grid::FACES {
        for y in 0..n {
            for x in 0..n {
                let i = fine_grid.index(face, x, y);
                coarse[coarse_grid.index(face, x / 2, y / 2)] += fine_grid.area(i) * fine[i];
            }
        }
    }
    for (i, c) in coarse.iter_mut().enumerate() {
        *c /= coarse_grid.area(i);
    }
}

/// [`restrict`] with the tables of the coarse grid.
fn restrict_maps(maps: &Maps, fine: &[f64], coarse: &mut [f64]) {
    coarse.fill(0.0);
    for ((&p, &a), &f) in maps.parent.iter().zip(&maps.fine_area).zip(fine) {
        coarse[p as usize] += a * f;
    }
    for (c, a) in coarse.iter_mut().zip(&maps.area) {
        *c /= a;
    }
}

/// The diagonal neighbors of cell `i`: the common neighbor of the two
/// neighbors of each corner, other than `i`.
pub fn diagonals(grid: &Grid, i: usize) -> [u32; 4] {
    let edges = grid.edges(i);
    std::array::from_fn(|corner| {
        let a = edges[corner % 2].neighbor as usize;
        let b = edges[2 + corner / 2].neighbor as usize;
        grid.edges(a)
            .iter()
            .map(|e| e.neighbor)
            .find(|&d| d as usize != i && grid.edges(b).iter().any(|f| f.neighbor == d))
            .unwrap_or(u32::MAX)
    })
}

/// Adds the coarse correction to the fine cells, by bilinear interpolation
/// from the coarse cell, its two neighbors on the side of the fine cell, and
/// the diagonal cell between them. At a corner of the cube, the three cells
/// there interpolate linearly.
fn prolong(fine_n: usize, maps: &Maps, coarse: &[f64], fine: &mut [f64]) {
    let nc = fine_n / 2;
    let mut at = 0;
    for face in 0..crate::grid::FACES {
        for y in 0..fine_n {
            for x in 0..fine_n {
                let c = (face * nc + y / 2) * nc + x / 2;
                let nb = &maps.neighbor[c];
                let cx = nb[x % 2] as usize;
                let cy = nb[2 + y % 2] as usize;
                let d = maps.diagonal[c][x % 2 + 2 * (y % 2)];
                fine[at] += if d == u32::MAX {
                    0.5 * coarse[c] + 0.25 * (coarse[cx] + coarse[cy])
                } else {
                    (9.0 * coarse[c] + 3.0 * (coarse[cx] + coarse[cy]) + coarse[d as usize]) / 16.0
                };
                at += 1;
            }
        }
    }
}

/// BiCGSTAB with a Jacobi preconditioner.
pub struct Bicgstab {
    precondition: Vec<f64>,
    r: Vec<f64>,
    r_hat: Vec<f64>,
    p: Vec<f64>,
    v: Vec<f64>,
    s: Vec<f64>,
    t: Vec<f64>,
    y: Vec<f64>,
    z: Vec<f64>,
    weighted: Vec<f64>,
    /// The iterate with the smallest residual.
    best: Vec<f64>,
}

impl Bicgstab {
    /// The buffers of a solve of `cells` unknowns.
    pub fn new(cells: usize) -> Bicgstab {
        let zeros = || vec![0.0; cells];
        Bicgstab {
            precondition: zeros(),
            r: zeros(),
            r_hat: zeros(),
            p: zeros(),
            v: zeros(),
            s: zeros(),
            t: zeros(),
            y: zeros(),
            z: zeros(),
            weighted: zeros(),
            best: zeros(),
        }
    }

    fn cells(&self) -> usize {
        self.precondition.len()
    }

    fn heap_bytes(&self) -> u64 {
        let f64s = [
            &self.precondition,
            &self.r,
            &self.r_hat,
            &self.p,
            &self.v,
            &self.s,
            &self.t,
            &self.y,
            &self.z,
            &self.weighted,
            &self.best,
        ]
        .iter()
        .map(|v| v.capacity())
        .sum::<usize>();
        (f64s * 8) as u64
    }

    /// Solves `diag·x − c ∇²(w·x) = b` for `x`, from `x = 0`, to a residual
    /// of `tolerance` relative to `b`. Returns the number of iterations. A
    /// solve that stops without the tolerance keeps the iterate with the
    /// smallest residual, because BiCGSTAB can diverge on a nearly singular
    /// system.
    #[allow(clippy::too_many_arguments)]
    pub fn solve(
        &mut self,
        stencil: &Stencil,
        diag: &[f64],
        c: f64,
        w: &[f64],
        b: &[f64],
        x: &mut [f64],
        tolerance: f64,
    ) -> usize {
        let n = b.len();
        for i in 0..n {
            self.precondition[i] = 1.0 / (diag[i] - c * w[i] * stencil.diagonal(i));
        }
        x.fill(0.0);
        self.r.copy_from_slice(b);
        self.r_hat.copy_from_slice(b);
        self.p.fill(0.0);
        self.v.fill(0.0);
        let limit = tolerance * dot(b, b).sqrt();
        if limit == 0.0 {
            return 0;
        }
        self.best.fill(0.0);
        let mut best = limit / tolerance;
        let (mut rho, mut alpha, mut omega) = (1.0, 1.0, 1.0);
        for iteration in 1..=MAX_ITERATIONS {
            let rho_new = dot(&self.r_hat, &self.r);
            let beta = rho_new / rho * (alpha / omega);
            rho = rho_new;
            for i in 0..n {
                self.p[i] = self.r[i] + beta * (self.p[i] - omega * self.v[i]);
                self.y[i] = self.precondition[i] * self.p[i];
            }
            apply(
                stencil,
                diag,
                c,
                w,
                &self.y,
                &mut self.weighted,
                &mut self.v,
            );
            alpha = rho / dot(&self.r_hat, &self.v);
            if !alpha.is_finite() {
                // A breakdown.
                x.copy_from_slice(&self.best);
                return iteration;
            }
            for i in 0..n {
                self.s[i] = self.r[i] - alpha * self.v[i];
            }
            let half = dot(&self.s, &self.s).sqrt();
            if half < limit {
                for (x, y) in x.iter_mut().zip(&self.y) {
                    *x += alpha * y;
                }
                return iteration;
            }
            for i in 0..n {
                self.z[i] = self.precondition[i] * self.s[i];
            }
            apply(
                stencil,
                diag,
                c,
                w,
                &self.z,
                &mut self.weighted,
                &mut self.t,
            );
            omega = dot(&self.t, &self.s) / dot(&self.t, &self.t);
            if !omega.is_finite() || omega == 0.0 {
                // A breakdown. The half step is the residual s.
                if half < best {
                    for (x, y) in x.iter_mut().zip(&self.y) {
                        *x += alpha * y;
                    }
                } else {
                    x.copy_from_slice(&self.best);
                }
                return iteration;
            }
            for (i, x) in x.iter_mut().enumerate() {
                *x += alpha * self.y[i] + omega * self.z[i];
                self.r[i] = self.s[i] - omega * self.t[i];
            }
            let size = dot(&self.r, &self.r).sqrt();
            if size < limit {
                return iteration;
            }
            if size < best {
                best = size;
                self.best.copy_from_slice(x);
            } else if !size.is_finite() {
                break;
            }
        }
        x.copy_from_slice(&self.best);
        MAX_ITERATIONS
    }
}

/// The restart length of GMRES.
const RESTART: usize = 40;

/// The Krylov basis and the work vectors of GMRES. They are allocated at
/// the first solve and reused.
#[derive(Default)]
struct Krylov {
    weighted: Vec<f64>,
    ax: Vec<f64>,
    v: Vec<f64>,
    basis: Vec<Vec<f64>>,
    zs: Vec<Vec<f64>>,
}

impl Krylov {
    fn fit(&mut self, n: usize) {
        if self.weighted.len() == n && self.basis.len() == RESTART + 1 {
            return;
        }
        let vector = || vec![0.0; n];
        self.weighted = vector();
        self.ax = vector();
        self.v = vector();
        self.basis = (0..=RESTART).map(|_| vector()).collect();
        self.zs = (0..RESTART).map(|_| vector()).collect();
    }

    fn heap_bytes(&self) -> u64 {
        let n = self.weighted.capacity();
        (n * (3 + self.basis.len() + self.zs.len()) * 8) as u64
    }
}

/// The grids and the work buffers of the solver.
pub struct Solver {
    /// The coarse grids. The finest grid is the grid of the model.
    grids: Arc<Vec<Grid>>,
    levels: Vec<Level>,
    coarsest: Bicgstab,
    krylov: Krylov,
    /// The coarse grids hold the restriction of the diagonal and `w` of the
    /// last solve.
    restricted: bool,
    /// GMRES keeps the area mean of each direction at 0.
    zero_mean: bool,
}

impl Solver {
    pub fn new(grid: &Grid) -> Solver {
        Solver::build(grid, Stencil::new, false)
    }

    /// A multigrid whose level `k` uses `operator(&grid_k)` in place of the
    /// Laplacian. The operator is fixed for the run.
    ///
    /// The sweeps use the sums of the absolute values of the rows, because
    /// the operator may be mostly skew.
    pub fn with_operator(grid: &Grid, operator: impl Fn(&Grid) -> Stencil) -> Solver {
        Solver::build(grid, operator, true)
    }

    fn build(grid: &Grid, operator: impl Fn(&Grid) -> Stencil, l1: bool) -> Solver {
        let sizes = face_sizes(grid.n());
        let grids: Vec<Grid> = sizes[1..].iter().map(|&n| Grid::new(n)).collect();
        let mut levels = vec![Level::new(grid, None, operator(grid), l1)];
        for (k, g) in grids.iter().enumerate() {
            let fine = if k == 0 { grid } else { &grids[k - 1] };
            levels.push(Level::new(g, Some(fine), operator(g), l1));
        }
        let coarsest = Bicgstab::new(grids.last().unwrap_or(grid).len());
        Solver {
            grids: Arc::new(grids),
            levels,
            coarsest,
            krylov: Krylov::default(),
            restricted: false,
            zero_mean: false,
        }
    }

    /// Makes GMRES keep the area mean of each direction at 0, for an
    /// operator whose constant mode is nearly singular and a right side
    /// with an area mean of 0. The V-cycle multiplies the constant part of
    /// a direction by the inverse of the small eigenvalue of that mode.
    pub fn set_zero_mean(&mut self) {
        self.zero_mean = true;
    }

    /// A solver for the same operator that shares the tables of this one and
    /// has its own buffers, to solve at the same time on another thread.
    pub fn sibling(&self) -> Solver {
        let levels = self
            .levels
            .iter()
            .map(|l| {
                let n = l.x.len();
                Level {
                    stencil: l.stencil.clone(),
                    l1: l.l1,
                    maps: l.maps.clone(),
                    diag: vec![0.0; n],
                    w: vec![0.0; n],
                    inv: vec![0.0; n],
                    x: vec![0.0; n],
                    b: vec![0.0; n],
                    r: vec![0.0; n],
                    weighted: vec![0.0; n],
                    unit: false,
                }
            })
            .collect();
        Solver {
            grids: self.grids.clone(),
            levels,
            coarsest: Bicgstab::new(self.coarsest.cells()),
            krylov: Krylov::default(),
            restricted: false,
            zero_mean: self.zero_mean,
        }
    }

    pub fn heap_bytes(&self) -> u64 {
        self.grids.iter().map(Grid::heap_bytes).sum::<u64>()
            + self.levels.iter().map(Level::heap_bytes).sum::<u64>()
            + self.coarsest.heap_bytes()
            + self.krylov.heap_bytes()
    }

    /// The heap bytes of a solver at face size `n`.
    pub fn bytes(n: usize) -> u64 {
        let sizes = face_sizes(n);
        let cells = |n: usize| (crate::grid::FACES * n * n) as u64;
        let mut bytes = 0;
        for (k, &n) in sizes.iter().enumerate() {
            let per_cell = (F64_PER_CELL * 8) as u64 + Stencil::BYTES_PER_CELL;
            bytes += cells(n) * per_cell + Stencil::mixed_bytes(n);
            if k > 0 {
                // The grid, the diagonals, the neighbors, and the area of
                // each coarse cell, and the parent and the area of each
                // cell of the grid above.
                let maps = 2 * size_of::<[u32; 4]>() as u64 + 8;
                bytes += cells(n) * (Grid::bytes_per_cell() + maps) + cells(sizes[k - 1]) * 12;
            }
        }
        bytes + cells(*sizes.last().unwrap()) * (BICGSTAB_F64_PER_CELL * 8) as u64
    }

    /// The heap bytes of the buffers of GMRES at face size `n`, which the
    /// first call of [`Solver::solve_gmres`] makes.
    pub fn krylov_bytes(n: usize) -> u64 {
        (crate::grid::FACES * n * n * (3 + 2 * RESTART + 1) * 8) as u64
    }

    /// The Laplacian of the grid.
    pub fn stencil(&self) -> &Stencil {
        &self.levels[0].stencil
    }

    /// Sets the coefficient of the Laplacian in each hemisphere.
    pub fn set_hemispheres(&mut self, north: f64, south: f64) {
        for level in &mut self.levels {
            Arc::make_mut(&mut level.stencil).set_hemispheres(north, south);
        }
    }

    /// One V-cycle from the level `levels[0]` on `grid`. `fresh`: the
    /// residual of `levels[0]` is up to date.
    fn cycle(levels: &mut [Level], fine_n: usize, c: f64, coarsest: &mut Bicgstab, fresh: bool) {
        let (fine, rest) = levels.split_first_mut().expect("a level");
        let Some(coarse) = rest.first_mut() else {
            coarsest.solve(
                &fine.stencil,
                &fine.diag,
                c,
                &fine.w,
                &fine.b,
                &mut fine.x,
                TOLERANCE,
            );
            return;
        };
        for sweep in 0..SWEEPS {
            fine.relax(c, sweep == 0 && fresh);
        }
        fine.residual(c);
        restrict_maps(&coarse.maps, &fine.r, &mut coarse.b);
        coarse.x.fill(0.0);
        Self::cycle(rest, fine_n / 2, c, coarsest, false);
        prolong(fine_n, &rest[0].maps, &rest[0].x, &mut fine.x);
        for _ in 0..SWEEPS {
            fine.relax(c, false);
        }
    }

    /// Solves for `x`, from `x = 0`. Returns the number of V-cycles.
    pub fn solve(
        &mut self,
        grid: &Grid,
        diag: &[f64],
        c: f64,
        w: &[f64],
        b: &[f64],
        x: &mut [f64],
    ) -> usize {
        self.solve_in(grid, diag, c, w, b, x, MAX_CYCLES)
    }

    /// Solves with restarted GMRES (Saad and Schultz 1986) from the initial
    /// `x`, with one V-cycle as a right preconditioner,
    /// until the residual relative to `b` is below `tolerance` or after
    /// `max_iterations` iterations. Returns the relative residual and the
    /// number of iterations.
    ///
    /// GMRES lowers the residual at each iteration, also for an operator
    /// that is mostly skew, as the damped mode of the air of a fast rotator.
    #[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
    pub fn solve_gmres(
        &mut self,
        grid: &Grid,
        diag: &[f64],
        c: f64,
        w: &[f64],
        b: &[f64],
        x: &mut [f64],
        tolerance: f64,
        max_iterations: usize,
    ) -> (f64, usize) {
        let n = b.len();
        let levels = &mut self.levels;
        let same = self.restricted && levels[0].diag == diag && levels[0].w == w;
        levels[0].diag.copy_from_slice(diag);
        levels[0].w.copy_from_slice(w);
        Self::prepare(levels, c, same);
        self.restricted = true;
        let size = dot(b, b).sqrt();
        if size == 0.0 {
            x.fill(0.0);
            return (0.0, 0);
        }
        self.krylov.fit(n);
        let Krylov {
            weighted,
            ax,
            v,
            basis,
            zs,
        } = &mut self.krylov;
        let mut h = vec![[0.0; RESTART + 1]; RESTART];
        let (mut cs, mut sn, mut g) = ([0.0; RESTART], [0.0; RESTART], [0.0; RESTART + 1]);
        let mut iterations = 0;
        let coarsest = &mut self.coarsest;
        let zero_mean = self.zero_mean;
        let mut residual;
        loop {
            if levels[0].unit {
                levels[0].stencil.apply_shifted(x, c, ax);
            } else {
                apply(&levels[0].stencil, diag, c, w, x, weighted, ax);
            }
            for i in 0..n {
                basis[0][i] = b[i] - ax[i];
            }
            let beta = dot(&basis[0], &basis[0]).sqrt();
            residual = beta / size;
            if residual < tolerance || iterations >= max_iterations {
                break;
            }
            for v in &mut basis[0] {
                *v /= beta;
            }
            g.fill(0.0);
            g[0] = beta;
            let mut used = 0;
            for j in 0..RESTART {
                if iterations >= max_iterations {
                    break;
                }
                iterations += 1;
                levels[0].b.copy_from_slice(&basis[j]);
                if zero_mean {
                    let mean = dot(&levels[0].b, grid.areas()) / grid.areas().iter().sum::<f64>();
                    levels[0].b.iter_mut().for_each(|z| *z -= mean);
                }
                levels[0].x.fill(0.0);
                Self::cycle(levels, grid.n(), c, coarsest, false);
                zs[j].copy_from_slice(&levels[0].x);
                let mut preconditioned = zs[j].iter().all(|v| v.is_finite());
                loop {
                    if !preconditioned {
                        // The x of each direction is kept, so a direction
                        // without the preconditioner is valid (flexible
                        // GMRES).
                        zs[j].copy_from_slice(&basis[j]);
                    }
                    if zero_mean {
                        let mean = dot(&zs[j], grid.areas()) / grid.areas().iter().sum::<f64>();
                        zs[j].iter_mut().for_each(|z| *z -= mean);
                    }
                    if levels[0].unit {
                        levels[0].stencil.apply_shifted(&zs[j], c, v);
                    } else {
                        apply(&levels[0].stencil, diag, c, w, &zs[j], weighted, v);
                    }
                    // On a nearly singular system, the V-cycle can give a
                    // finite direction whose image overflows.
                    if preconditioned && !dot(v, v).is_finite() {
                        preconditioned = false;
                    } else {
                        break;
                    }
                }
                // Modified Gram-Schmidt.
                for k in 0..=j {
                    h[j][k] = dot(v, &basis[k]);
                    for i in 0..n {
                        v[i] -= h[j][k] * basis[k][i];
                    }
                }
                h[j][j + 1] = dot(v, v).sqrt();
                if h[j][j + 1] > 0.0 {
                    for i in 0..n {
                        basis[j + 1][i] = v[i] / h[j][j + 1];
                    }
                } else {
                    basis[j + 1].fill(0.0);
                }
                // The Givens rotations of the columns before, then a new one.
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
                if g[j + 1].abs() / size < tolerance || h[j][j] == 0.0 {
                    break;
                }
            }
            // The update from the triangular system.
            let mut yv = [0.0; RESTART];
            for k in (0..used).rev() {
                let mut sum = g[k];
                for l in k + 1..used {
                    sum -= h[l][k] * yv[l];
                }
                yv[k] = if h[k][k] != 0.0 { sum / h[k][k] } else { 0.0 };
            }
            for k in 0..used {
                for i in 0..n {
                    x[i] += yv[k] * zs[k][i];
                }
            }
            if used == 0 {
                break;
            }
        }
        (residual, iterations)
    }

    /// Restricts the diagonal and `w` to the coarse grids and sets the
    /// inverse diagonals.
    fn prepare(levels: &mut [Level], c: f64, same: bool) {
        for k in 1..levels.len() {
            if same {
                break;
            }
            let (fine, coarse) = levels.split_at_mut(k);
            let (fine, coarse) = (&fine[k - 1], &mut coarse[0]);
            restrict_maps(&coarse.maps, &fine.diag, &mut coarse.diag);
            restrict_maps(&coarse.maps, &fine.w, &mut coarse.w);
        }
        for level in levels.iter_mut() {
            if !same {
                level.unit =
                    level.diag.iter().all(|&d| d == 1.0) && level.w.iter().all(|&w| w == 1.0);
            }
            for i in 0..level.inv.len() {
                let diagonal = level.diag[i] - c * level.w[i] * level.stencil.diagonal(i);
                level.inv[i] = if level.l1 {
                    let (columns, weights) =
                        (&level.stencil.columns()[i], &level.stencil.weights()[i]);
                    let off: f64 = (1..columns.len())
                        .map(|k| (c * level.w[columns[k] as usize] * weights[k]).abs())
                        .sum();
                    1.0 / (diagonal.abs() + off)
                } else {
                    1.0 / diagonal
                };
            }
        }
    }

    /// Solves for `x`, from `x = 0`, in at most `max_cycles` V-cycles.
    /// Returns the number of V-cycles.
    #[allow(clippy::too_many_arguments)]
    pub fn solve_in(
        &mut self,
        grid: &Grid,
        diag: &[f64],
        c: f64,
        w: &[f64],
        b: &[f64],
        x: &mut [f64],
        max_cycles: usize,
    ) -> usize {
        let levels = &mut self.levels;
        let same = self.restricted && levels[0].diag == diag && levels[0].w == w;
        levels[0].diag.copy_from_slice(diag);
        levels[0].w.copy_from_slice(w);
        levels[0].b.copy_from_slice(b);
        levels[0].x.fill(0.0);
        Self::prepare(levels, c, same);
        self.restricted = true;
        let limit = TOLERANCE * dot(b, b).sqrt();
        let mut cycles = 0;
        if limit > 0.0 {
            loop {
                levels[0].residual(c);
                let r = &levels[0].r;
                if dot(r, r).sqrt() < limit || cycles == max_cycles {
                    break;
                }
                Self::cycle(levels, grid.n(), c, &mut self.coarsest, true);
                cycles += 1;
            }
        }
        x.copy_from_slice(&levels[0].x);
        cycles
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Vector;
    use crate::ops;

    /// The real spherical harmonic `Y₃²`, up to a constant, at a unit vector.
    fn y32([x, y, z]: Vector) -> f64 {
        z * (x * x - y * y)
    }

    #[test]
    fn an_implicit_step_damps_a_harmonic_at_its_rate() {
        // (q₁ − q₀)/dt = ∇²q₁, and ∇²Y₃² = −12 Y₃², so q₁ = q₀ / (1 + 12 dt).
        let grid = Grid::new(32);
        let mut solver = Solver::new(&grid);
        let n = grid.len();
        let dt = 0.05;
        let q0: Vec<f64> = (0..n).map(|i| y32(grid.center(i))).collect();
        let diag = vec![1.0 / dt; n];
        let w = vec![1.0; n];
        let mut g = vec![[0.0; 3]; n];
        let mut b = vec![0.0; n];
        ops::laplacian(&grid, &q0, None, &mut g, &mut b);
        let mut dq = vec![0.0; n];
        let iterations = solver.solve(&grid, &diag, 1.0, &w, &b, &mut dq);
        assert!(iterations < MAX_CYCLES);
        let factor = 1.0 / (1.0 + 12.0 * dt);
        let (mut num, mut den) = (0.0, 0.0);
        for i in 0..n {
            let q1 = q0[i] + dq[i];
            num += q1 * q0[i] * grid.area(i);
            den += q0[i] * q0[i] * grid.area(i);
        }
        let measured = num / den;
        assert!(
            (measured / factor - 1.0).abs() < 0.01,
            "{measured} {factor}"
        );
    }

    #[test]
    fn the_stencil_is_the_laplacian() {
        let grid = Grid::new(16);
        let n = grid.len();
        let q: Vec<f64> = (0..n)
            .map(|i| {
                let [x, y, z] = grid.center(i);
                (3.0 * x).sin() + y * z + z * z * z
            })
            .collect();
        let (mut a, mut b, mut g) = (vec![0.0; n], vec![0.0; n], vec![[0.0; 3]; n]);
        ops::laplacian(&grid, &q, None, &mut g, &mut a);
        Stencil::new(&grid).apply(&q, &mut b);
        for (a, b) in a.iter().zip(&b) {
            assert!((a - b).abs() < 1e-9 * a.abs().max(1.0), "{a} {b}");
        }
    }

    #[test]
    fn the_solve_meets_its_tolerance() {
        let grid = Grid::new(16);
        let mut solver = Solver::new(&grid);
        let n = grid.len();
        let diag: Vec<f64> = (0..n).map(|i| 1.0 + grid.center(i)[0].abs()).collect();
        let w: Vec<f64> = (0..n).map(|i| 2.0 + grid.center(i)[2]).collect();
        let b: Vec<f64> = (0..n).map(|i| grid.center(i)[1] + 0.3).collect();
        let mut x = vec![0.0; n];
        solver.solve(&grid, &diag, 0.5, &w, &b, &mut x);
        let mut ax = vec![0.0; n];
        let mut weighted = vec![0.0; n];
        apply(solver.stencil(), &diag, 0.5, &w, &x, &mut weighted, &mut ax);
        let err: f64 = ax
            .iter()
            .zip(&b)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!(err < 1e-7 * dot(&b, &b).sqrt(), "{err}");
    }

    /// A system where the Laplacian outweighs the diagonal at fine grids,
    /// with a diagonal and a `w` that vary.
    fn system(grid: &Grid) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        let n = grid.len();
        let diag = (0..n).map(|i| 1.0 + grid.center(i)[0].abs()).collect();
        let w = (0..n).map(|i| 2.0 + grid.center(i)[2]).collect();
        let b = (0..n)
            .map(|i| {
                let [x, y, z] = grid.center(i);
                (5.0 * x).sin() * y + z + ((i * 7919) % 101) as f64 / 1010.0
            })
            .collect();
        (diag, w, b)
    }

    #[test]
    fn the_cycles_do_not_grow_with_the_grid_and_agree_with_bicgstab() {
        let mut cycles = Vec::new();
        for n in [32, 64, 128, 256] {
            let grid = Grid::new(n);
            let (diag, w, b) = system(&grid);
            let mut solver = Solver::new(&grid);
            let mut x = vec![0.0; grid.len()];
            cycles.push(solver.solve(&grid, &diag, 1.0, &w, &b, &mut x));
            let mut reference = vec![0.0; grid.len()];
            let iterations = Bicgstab::new(grid.len()).solve(
                solver.stencil(),
                &diag,
                1.0,
                &w,
                &b,
                &mut reference,
                TOLERANCE,
            );
            assert!(iterations < MAX_ITERATIONS, "{n}: {iterations}");
            let error = x
                .iter()
                .zip(&reference)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt();
            let size = dot(&reference, &reference).sqrt();
            assert!(error < 100.0 * TOLERANCE * size, "{n}: {error} {size}");
        }
        // BiCGSTAB needs about twice the iterations for each doubling.
        assert!(cycles.iter().all(|&k| k <= cycles[0] + 2), "{cycles:?}");
    }

    #[test]
    fn a_breakdown_of_bicgstab_leaves_a_finite_solution() {
        // A zero operator: the first step of BiCGSTAB divides 0 by 0.
        let grid = Grid::new(8);
        let solver = Solver::new(&grid);
        let n = grid.len();
        let (diag, w) = (vec![0.0; n], vec![0.0; n]);
        let b: Vec<f64> = (0..n).map(|i| grid.center(i)[2]).collect();
        let mut x = vec![1.0; n];
        Bicgstab::new(n).solve(solver.stencil(), &diag, 0.0, &w, &b, &mut x, 1e-8);
        assert!(x.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn gmres_meets_its_tolerance() {
        let grid = Grid::new(32);
        let (diag, w, b) = system(&grid);
        let mut solver = Solver::new(&grid);
        let mut x = vec![0.0; grid.len()];
        let (residual, iterations) =
            solver.solve_gmres(&grid, &diag, 1.0, &w, &b, &mut x, 1e-6, 500);
        assert!(
            residual < 1e-6 && iterations < 500,
            "{residual} {iterations}"
        );
    }
}
