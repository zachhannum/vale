//! The wind-driven gyres of the sea: the Stommel equation for the
//! streamfunction of the transport of the upper ocean, on a grid of at most
//! [`MAX_FACE`] cells on each face.

use std::f64::consts::PI;

use crate::Setup;
use crate::circulation::east_north;
use crate::grid::{Grid, Vector, add, cross, dot, scale};
use crate::ops::{gradient, tangent_part};

/// The largest face size of the grid of the gyres.
pub const MAX_FACE: usize = 64;
/// The width of the western boundary layer, in cells of the grid of the
/// gyres.
const BOUNDARY_CELLS: f64 = 2.0;
const MAX_ITERATIONS: usize = 4000;
const TOLERANCE: f64 = 1e-6;
const WATER_DENSITY: f64 = 1025.0;

/// The face size of the grid of the gyres of a model at face size `n`.
pub fn face_size(n: usize) -> usize {
    n.min(MAX_FACE)
}

/// The solver of the gyres, with its grid.
pub struct Gyres {
    grid: Grid,
    land: Vec<bool>,
    /// The cell of the grid of the gyres that holds each cell of the model.
    parent: Vec<u32>,
    /// The operator on the sea cells: the diagonal and the weight of each
    /// edge.
    diag: Vec<f64>,
    coef: Vec<[f64; 4]>,
    psi: Vec<f64>,
    stress: Vec<Vector>,
    weight: Vec<f64>,
    flow: Vec<Vector>,
    rhs: Vec<f64>,
    r: Vec<f64>,
    r0: Vec<f64>,
    p: Vec<f64>,
    v: Vec<f64>,
    s: Vec<f64>,
    t: Vec<f64>,
    y: Vec<f64>,
    iterations: usize,
}

impl Gyres {
    pub fn new(fine: &Grid, setup: &Setup) -> Gyres {
        let m = face_size(fine.n());
        let grid = Grid::new(m);
        let ratio = fine.n() / m;
        let parent: Vec<u32> = (0..fine.len())
            .map(|i| {
                let (face, x, y) = fine.face_xy(i);
                grid.index(face, x / ratio, y / ratio) as u32
            })
            .collect();
        let k = grid.len();
        let mut count = vec![0usize; k];
        for (i, &p) in parent.iter().enumerate() {
            if !setup.land[i] {
                count[p as usize] += 1;
            }
        }
        // A cell of the gyres is sea if at least half of its cells are.
        let land: Vec<bool> = count.iter().map(|&c| 2 * c < ratio * ratio).collect();
        let a = setup.radius_m;
        let omega = setup.omega;
        let dx = a * PI / 2.0 / m as f64;
        let friction = BOUNDARY_CELLS * dx * 2.0 * omega.abs() / a;
        let mut diag = vec![0.0; k];
        let mut coef = vec![[0.0; 4]; k];
        for i in 0..k {
            if land[i] {
                continue;
            }
            let c = grid.center(i);
            let (east, _) = east_north(c);
            let beta = 2.0 * omega * (1.0 - c[2] * c[2]).max(0.0).sqrt() / a;
            let area = grid.area(i);
            for (slot, e) in grid.edges(i).iter().enumerate() {
                let w = e.length / (e.distance * area * a * a);
                let b = e.length * dot(e.normal, east) / (2.0 * area * a);
                let weight = friction * w + beta * b;
                diag[i] += weight;
                if !land[e.neighbor as usize] {
                    coef[i][slot] = -weight;
                }
            }
        }
        let zeros = || vec![0.0; k];
        Gyres {
            land,
            parent,
            diag,
            coef,
            psi: zeros(),
            stress: vec![[0.0; 3]; k],
            weight: zeros(),
            flow: vec![[0.0; 3]; k],
            rhs: zeros(),
            r: zeros(),
            r0: zeros(),
            p: zeros(),
            v: zeros(),
            s: zeros(),
            t: zeros(),
            y: zeros(),
            iterations: 0,
            grid,
        }
    }

    /// The streamfunction of the transport, in m³/s, on the grid of the
    /// gyres.
    pub fn streamfunction(&self) -> &[f64] {
        &self.psi
    }

    /// Sets the streamfunction, if it has the size of the grid of the
    /// gyres.
    pub fn set_streamfunction(&mut self, psi: &[f64]) {
        if psi.len() == self.psi.len() {
            self.psi.copy_from_slice(psi);
        }
    }

    pub fn iterations(&self) -> usize {
        self.iterations
    }

    /// Solves the streamfunction from the wind stress of each cell of the
    /// model, in N/m², from the streamfunction of the last solve.
    pub fn solve(&mut self, fine: &Grid, setup: &Setup, stress: &[Vector]) {
        let k = self.grid.len();
        self.stress.fill([0.0; 3]);
        self.weight.fill(0.0);
        for (i, &p) in self.parent.iter().enumerate() {
            let w = fine.area(i);
            let p = p as usize;
            self.stress[p] = add(self.stress[p], scale(stress[i], w));
            self.weight[p] += w;
        }
        for i in 0..k {
            let c = self.grid.center(i);
            self.stress[i] = tangent_part(scale(self.stress[i], 1.0 / self.weight[i]), c);
        }
        // The curl of the stress, with the sign of the system.
        let a = setup.radius_m;
        for i in 0..k {
            self.rhs[i] = 0.0;
            if self.land[i] {
                continue;
            }
            let c = self.grid.center(i);
            let mut sum = 0.0;
            for e in self.grid.edges(i) {
                let tau = scale(add(self.stress[i], self.stress[e.neighbor as usize]), 0.5);
                sum += e.length * dot(tau, cross(c, e.normal));
            }
            self.rhs[i] = -sum / (a * self.grid.area(i) * WATER_DENSITY);
        }
        self.iterations = self.bicgstab();
    }

    /// The transport of the upper ocean at each cell of the model, in m²/s,
    /// from the streamfunction. 0 on land.
    pub fn transport(&mut self, fine: &Grid, setup: &Setup, out: &mut [Vector]) {
        let a = setup.radius_m;
        gradient(&self.grid, &self.psi, &mut self.flow);
        for i in 0..self.grid.len() {
            let c = self.grid.center(i);
            self.flow[i] = if self.land[i] {
                [0.0; 3]
            } else {
                cross(c, scale(tangent_part(self.flow[i], c), 1.0 / a))
            };
        }
        // A tent over the cell of the gyres and its neighbors, with a
        // radius of one cell of the gyres.
        let radius = PI / 2.0 / self.grid.n() as f64;
        for (i, out) in out.iter_mut().enumerate() {
            *out = [0.0; 3];
            if setup.land[i] {
                continue;
            }
            let d = fine.center(i);
            let p = self.parent[i] as usize;
            let mut sum = [0.0; 3];
            let mut total = 0.0;
            let cells =
                std::iter::once(p).chain(self.grid.edges(p).iter().map(|e| e.neighbor as usize));
            for j in cells {
                if self.land[j] {
                    continue;
                }
                let dist = dot(d, self.grid.center(j)).clamp(-1.0, 1.0).acos();
                let w = (1.0 - dist / radius).max(0.0);
                sum = add(sum, scale(self.flow[j], w));
                total += w;
            }
            if total > 0.0 {
                *out = tangent_part(scale(sum, 1.0 / total), d);
            }
        }
    }

    /// BiCGSTAB with a Jacobi preconditioner. Returns the iterations.
    fn bicgstab(&mut self) -> usize {
        let grid = &self.grid;
        let land = &self.land;
        let n = grid.len();
        let apply = |coef: &[[f64; 4]], diag: &[f64], x: &[f64], out: &mut [f64]| {
            for i in 0..n {
                if land[i] {
                    out[i] = 0.0;
                    continue;
                }
                let mut v = diag[i] * x[i];
                for (e, w) in grid.edges(i).iter().zip(coef[i]) {
                    v += w * x[e.neighbor as usize];
                }
                out[i] = v;
            }
        };
        let pre = |diag: &[f64], x: &[f64], out: &mut [f64]| {
            for i in 0..n {
                out[i] = if land[i] { 0.0 } else { x[i] / diag[i] };
            }
        };
        let dotp = |a: &[f64], b: &[f64]| -> f64 { a.iter().zip(b).map(|(x, y)| x * y).sum() };
        let norm_b = dotp(&self.rhs, &self.rhs).sqrt();
        // With no coast, the streamfunction has no boundary and no gyres.
        if norm_b == 0.0 || !land.iter().any(|&l| l) {
            self.psi.fill(0.0);
            return 0;
        }
        apply(&self.coef, &self.diag, &self.psi, &mut self.v);
        for i in 0..n {
            self.r[i] = self.rhs[i] - self.v[i];
        }
        self.r0.copy_from_slice(&self.r);
        let (mut rho, mut alpha, mut omega) = (1.0, 1.0, 1.0);
        self.v.fill(0.0);
        self.p.fill(0.0);
        let mut iterations = 0;
        while iterations < MAX_ITERATIONS {
            if dotp(&self.r, &self.r).sqrt() <= TOLERANCE * norm_b {
                break;
            }
            let next = dotp(&self.r0, &self.r);
            if next == 0.0 {
                break;
            }
            let beta = next / rho * alpha / omega;
            rho = next;
            for i in 0..n {
                self.p[i] = self.r[i] + beta * (self.p[i] - omega * self.v[i]);
            }
            pre(&self.diag, &self.p, &mut self.y);
            apply(&self.coef, &self.diag, &self.y, &mut self.v);
            alpha = rho / dotp(&self.r0, &self.v);
            for i in 0..n {
                self.s[i] = self.r[i] - alpha * self.v[i];
                self.psi[i] += alpha * self.y[i];
            }
            iterations += 1;
            if dotp(&self.s, &self.s).sqrt() <= TOLERANCE * norm_b {
                break;
            }
            pre(&self.diag, &self.s, &mut self.y);
            apply(&self.coef, &self.diag, &self.y, &mut self.t);
            let tt = dotp(&self.t, &self.t);
            omega = if tt > 0.0 {
                dotp(&self.t, &self.s) / tt
            } else {
                0.0
            };
            for i in 0..n {
                self.psi[i] += omega * self.y[i];
                self.r[i] = self.s[i] - omega * self.t[i];
            }
            if omega == 0.0 {
                break;
            }
        }
        iterations
    }

    pub fn heap_bytes(&self) -> u64 {
        let f64s = [
            &self.diag,
            &self.psi,
            &self.weight,
            &self.rhs,
            &self.r,
            &self.r0,
            &self.p,
            &self.v,
            &self.s,
            &self.t,
            &self.y,
        ]
        .iter()
        .map(|v| v.capacity())
        .sum::<usize>();
        let vectors = self.stress.capacity() + self.flow.capacity();
        self.grid.heap_bytes()
            + (f64s * 8 + vectors * 24 + self.coef.capacity() * 32) as u64
            + self.land.capacity() as u64
            + self.parent.capacity() as u64 * 4
    }
}

/// The heap bytes of the gyres of a model at face size `n`.
pub fn bytes(n: usize) -> u64 {
    let m = face_size(n);
    let k = crate::grid::FACES * m * m;
    let cells = crate::grid::FACES * n * n;
    // The grid, the land, the operator, the vectors, and the f64 buffers.
    let per = Grid::bytes_per_cell() + 1 + 8 + 32 + 2 * 24 + 10 * 8;
    k as u64 * per + cells as u64 * 4
}
