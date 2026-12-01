//! The transport of a tracer by the mass fluxes of one level: the mass
//! `δp` and the mixing ratio `q` at the cells, the mass flux per unit length
//! through the edges. The mass and `δp q` move with the same flux in each
//! stage, so a uniform `q` stays uniform. The time scheme is the strong
//! stability preserving Runge–Kutta scheme of the third order (Shu and
//! Osher 1988).
//!
//! The value of `q` at an edge comes from the cell that the flux leaves.
//! The flux limiter keeps the tracer mass of each cell positive: the
//! antidiffusive flux (the difference to the upwind flux) of a cell is
//! scaled so that the cell does not lose more than the upwind step leaves
//! (Zalesak 1979; Skamarock 2006).

use std::sync::Arc;

use crate::dycore::Mesh;
use crate::dycore::horizontal::divergence;
use crate::grid::{Grid, Vector, dot, sub};
use crate::ops;
use crate::solver::diagonals;

/// How the value at an edge comes from the cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reconstruction {
    /// The least-squares gradient with the limiter of Barth and Jespersen.
    LimitedGradient,
    /// The least-squares gradient.
    Gradient,
    /// A quadratic from the cell, its four neighbors, and the cells at its
    /// diagonals: third order.
    Quadratic,
}

pub const NEIGHBORS: usize = 8;

/// The weights of the quadratic fit of each cell, at the midpoints of its
/// four edges.
struct Quadratic {
    cells: Vec<[u32; NEIGHBORS]>,
    weights: Vec<[[f64; NEIGHBORS]; 4]>,
}

impl Quadratic {
    fn new(grid: &Grid, mesh: &Mesh) -> Quadratic {
        let mut cells = Vec::with_capacity(mesh.cells);
        let mut weights = Vec::with_capacity(mesh.cells);
        for i in 0..mesh.cells {
            let c = mesh.cell_center[i];
            let [e1, e2] = mesh.basis[i];
            let plane = |off: Vector| [dot(off, e1), dot(off, e2)];
            let mut list = [i as u32; NEIGHBORS];
            let mut points = [[0.0; 2]; NEIGHBORS];
            let mut count = 0;
            let mut push = |cell: u32, list: &mut [u32; NEIGHBORS]| {
                let p = mesh.cell_center[cell as usize];
                let off = sub([p[0] / dot(p, c), p[1] / dot(p, c), p[2] / dot(p, c)], c);
                list[count] = cell;
                points[count] = plane(off);
                count += 1;
            };
            for e in grid.edges(i) {
                push(e.neighbor, &mut list);
            }
            for d in diagonals(grid, i) {
                if d != u32::MAX {
                    push(d, &mut list);
                }
            }
            // The normal equations for (g1, g2, h11, h12, h22).
            let row = |x: [f64; 2]| {
                [
                    x[0],
                    x[1],
                    0.5 * x[0] * x[0],
                    x[0] * x[1],
                    0.5 * x[1] * x[1],
                ]
            };
            let mut n = [[0.0; 5]; 5];
            for k in 0..count {
                let r = row(points[k]);
                let w = 1.0 / (points[k][0].powi(2) + points[k][1].powi(2));
                for a in 0..5 {
                    for b in 0..5 {
                        n[a][b] += w * r[a] * r[b];
                    }
                }
            }
            // theta[a][k]: the weight of neighbor k in parameter a.
            let mut theta = [[0.0; NEIGHBORS]; 5];
            for k in 0..count {
                let r = row(points[k]);
                let w = 1.0 / (points[k][0].powi(2) + points[k][1].powi(2));
                let rhs: [f64; 5] = std::array::from_fn(|a| w * r[a]);
                let sol = solve5(n, rhs);
                for a in 0..5 {
                    theta[a][k] = sol[a];
                }
            }
            let mut w_edges = [[0.0; NEIGHBORS]; 4];
            for (s, e) in grid.edges(i).iter().enumerate() {
                let r = row(plane(e.mid_offset));
                for k in 0..count {
                    w_edges[s][k] = (0..5).map(|a| r[a] * theta[a][k]).sum();
                }
            }
            cells.push(list);
            weights.push(w_edges);
        }
        Quadratic { cells, weights }
    }
}

/// The quadratic fit of the tracer: for each cell, its 8 neighbors (the
/// cell itself fills the entries that a cube corner leaves out, with the
/// weight 0), and for each of its 4 edges the weights of the 8 neighbors
/// in the value at the midpoint of the edge. For the transport of a tracer
/// on another device.
pub fn quadratic_tables(
    grid: &Grid,
    mesh: &Mesh,
) -> (Vec<[u32; NEIGHBORS]>, Vec<[[f64; NEIGHBORS]; 4]>) {
    let q = Quadratic::new(grid, mesh);
    (q.cells, q.weights)
}

/// Solves a 5 by 5 system by Gaussian elimination with pivoting.
fn solve5(mut a: [[f64; 5]; 5], mut b: [f64; 5]) -> [f64; 5] {
    for col in 0..5 {
        let p = (col..5)
            .max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))
            .unwrap();
        a.swap(col, p);
        b.swap(col, p);
        for r in col + 1..5 {
            let f = a[r][col] / a[col][col];
            for c in col..5 {
                a[r][c] -= f * a[col][c];
            }
            b[r] -= f * b[col];
        }
    }
    let mut x = [0.0; 5];
    for r in (0..5).rev() {
        let s: f64 = (r + 1..5).map(|c| a[r][c] * x[c]).sum();
        x[r] = (b[r] - s) / a[r][r];
    }
    x
}

/// The transport of one tracer on one level.
pub struct Tracer {
    pub reconstruction: Reconstruction,
    /// Keep the tracer mass of each cell positive.
    pub positive: bool,
    quadratic: Option<Arc<Quadratic>>,
    gradient: Vec<Vector>,
    limiter: Vec<f64>,
    q: Vec<f64>,
    high: Vec<f64>,
    low: Vec<f64>,
    div: Vec<f64>,
    ratio: Vec<f64>,
    /// The stages of the time scheme: the mass and `δp q`.
    stage: [(Vec<f64>, Vec<f64>); 2],
    start: (Vec<f64>, Vec<f64>),
}

impl Tracer {
    pub fn new(grid: &Grid, mesh: &Mesh, reconstruction: Reconstruction, positive: bool) -> Self {
        let (nc, ne) = (mesh.cells, mesh.edges);
        let pair = || (vec![0.0; nc], vec![0.0; nc]);
        Tracer {
            reconstruction,
            positive,
            quadratic: (reconstruction == Reconstruction::Quadratic)
                .then(|| Arc::new(Quadratic::new(grid, mesh))),
            gradient: vec![[0.0; 3]; nc],
            limiter: vec![1.0; nc],
            q: vec![0.0; nc],
            high: vec![0.0; ne],
            low: vec![0.0; ne],
            div: vec![0.0; nc],
            ratio: vec![1.0; nc],
            stage: [pair(), pair()],
            start: pair(),
        }
    }

    /// A tracer on another level of the same mesh, with the same tables.
    pub fn sibling(&self, mesh: &Mesh) -> Self {
        let (nc, ne) = (mesh.cells, mesh.edges);
        let pair = || (vec![0.0; nc], vec![0.0; nc]);
        Tracer {
            reconstruction: self.reconstruction,
            positive: self.positive,
            quadratic: self.quadratic.clone(),
            gradient: vec![[0.0; 3]; nc],
            limiter: vec![1.0; nc],
            q: vec![0.0; nc],
            high: vec![0.0; ne],
            low: vec![0.0; ne],
            div: vec![0.0; nc],
            ratio: vec![1.0; nc],
            stage: [pair(), pair()],
            start: pair(),
        }
    }

    /// The tracer flux through each edge, per unit length, from the
    /// reconstruction at the midpoint, into `self.high`.
    fn edge_fluxes(&mut self, grid: &Grid, mesh: &Mesh, flux: &[f64]) {
        let q = &self.q;
        match self.reconstruction {
            Reconstruction::Quadratic => {
                let quad = self.quadratic.as_ref().unwrap();
                for e in 0..mesh.edges {
                    let side = usize::from(flux[e] < 0.0);
                    let c = mesh.edge_cells[e][side] as usize;
                    let w = &quad.weights[c][mesh.edge_slots[e][side] as usize];
                    let mut v = q[c];
                    for k in 0..NEIGHBORS {
                        v += w[k] * (q[quad.cells[c][k] as usize] - q[c]);
                    }
                    self.high[e] = flux[e] * v;
                }
            }
            r => {
                ops::gradient(grid, q, &mut self.gradient);
                for (i, phi) in self.limiter.iter_mut().enumerate() {
                    *phi = if r == Reconstruction::LimitedGradient {
                        ops::barth_jespersen(grid, q, &self.gradient, i)
                    } else {
                        1.0
                    };
                }
                for e in 0..mesh.edges {
                    let side = usize::from(flux[e] < 0.0);
                    let c = mesh.edge_cells[e][side] as usize;
                    let offset = grid.edges(c)[mesh.edge_slots[e][side] as usize].mid_offset;
                    self.high[e] =
                        flux[e] * (q[c] + self.limiter[c] * dot(self.gradient[c], offset));
                }
            }
        }
    }

    /// The largest share of its mass that a cell loses in a step of `dt`
    /// with the flux through its edges: the Courant number of the
    /// transport.
    pub fn courant(&self, mesh: &Mesh, a: f64, flux: &[f64], m: &[f64], dt: f64) -> f64 {
        let mut worst: f64 = 0.0;
        for i in 0..mesh.cells {
            let mut out = 0.0;
            for k in 0..4 {
                let e = mesh.cell_edges[i][k] as usize;
                out += (mesh.cell_sign[i][k] * flux[e] * mesh.edge_len[e]).max(0.0);
            }
            worst = worst.max(out * dt / (mesh.cell_area[i] * a * m[i]));
        }
        worst
    }

    /// One forward step of the mass `m` and `mq = δp q` into `m_out` and
    /// `mq_out`.
    #[allow(clippy::too_many_arguments)]
    fn forward(
        &mut self,
        grid: &Grid,
        mesh: &Mesh,
        a: f64,
        flux: &[f64],
        m: &[f64],
        mq: &[f64],
        dt: f64,
        m_out: &mut [f64],
        mq_out: &mut [f64],
    ) {
        for i in 0..mesh.cells {
            self.q[i] = mq[i] / m[i];
        }
        self.edge_fluxes(grid, mesh, flux);
        if !self.positive {
            divergence(mesh, a, &self.high, &mut self.div);
            for i in 0..mesh.cells {
                mq_out[i] = mq[i] - dt * self.div[i];
            }
        } else {
            for e in 0..mesh.edges {
                let side = usize::from(flux[e] < 0.0);
                self.low[e] = flux[e] * self.q[mesh.edge_cells[e][side] as usize];
            }
            divergence(mesh, a, &self.low, &mut self.div);
            // The upwind step, then the antidiffusive flux with the share
            // that each donor cell can give.
            for i in 0..mesh.cells {
                mq_out[i] = mq[i] - dt * self.div[i];
            }
            for e in 0..mesh.edges {
                self.high[e] -= self.low[e];
            }
            for i in 0..mesh.cells {
                let mut out = 0.0;
                for k in 0..4 {
                    let e = mesh.cell_edges[i][k] as usize;
                    out += (mesh.cell_sign[i][k] * self.high[e] * mesh.edge_len[e]).max(0.0);
                }
                out *= dt / (mesh.cell_area[i] * a);
                self.ratio[i] = if out > mq_out[i].max(0.0) {
                    mq_out[i].max(0.0) / out
                } else {
                    1.0
                };
            }
            for e in 0..mesh.edges {
                let donor = mesh.edge_cells[e][usize::from(self.high[e] < 0.0)] as usize;
                self.high[e] *= self.ratio[donor];
            }
            divergence(mesh, a, &self.high, &mut self.div);
            for i in 0..mesh.cells {
                mq_out[i] -= dt * self.div[i];
            }
        }
        divergence(mesh, a, flux, &mut self.div);
        for i in 0..mesh.cells {
            m_out[i] = m[i] - dt * self.div[i];
        }
    }

    /// One forward Euler step.
    #[allow(clippy::too_many_arguments)]
    pub fn step_euler(
        &mut self,
        grid: &Grid,
        mesh: &Mesh,
        a: f64,
        flux: &[f64],
        mass: &mut [f64],
        q: &mut [f64],
        dt: f64,
    ) {
        let mq: Vec<f64> = mass.iter().zip(q.iter()).map(|(m, q)| m * q).collect();
        let m_in = mass.to_vec();
        self.forward(grid, mesh, a, flux, &m_in, &mq, dt, mass, q);
        for (q, m) in q.iter_mut().zip(mass.iter()) {
            *q /= m;
        }
    }

    /// One step of the Runge–Kutta scheme, with the same flux in each
    /// stage. `mass` is `δp` and `q` the mixing ratio.
    #[allow(clippy::too_many_arguments)]
    pub fn step_rk3(
        &mut self,
        grid: &Grid,
        mesh: &Mesh,
        a: f64,
        flux: &[f64],
        mass: &mut [f64],
        q: &mut [f64],
        dt: f64,
    ) {
        let n = mesh.cells;
        let mut start = std::mem::take(&mut self.start);
        let mut st = std::mem::take(&mut self.stage);
        start.0.copy_from_slice(mass);
        for i in 0..n {
            start.1[i] = mass[i] * q[i];
        }
        let (s0, s1) = st.split_at_mut(1);
        let (a_m, a_mq) = (&mut s0[0].0, &mut s0[0].1);
        let (b_m, b_mq) = (&mut s1[0].0, &mut s1[0].1);
        self.forward(grid, mesh, a, flux, &start.0, &start.1, dt, a_m, a_mq);
        self.forward(grid, mesh, a, flux, a_m, a_mq, dt, b_m, b_mq);
        for i in 0..n {
            b_m[i] = 0.75 * start.0[i] + 0.25 * b_m[i];
            b_mq[i] = 0.75 * start.1[i] + 0.25 * b_mq[i];
        }
        self.forward(grid, mesh, a, flux, b_m, b_mq, dt, a_m, a_mq);
        for i in 0..n {
            mass[i] = (start.0[i] + 2.0 * a_m[i]) / 3.0;
            q[i] = (start.1[i] + 2.0 * a_mq[i]) / 3.0 / mass[i];
        }
        self.start = start;
        self.stage = st;
    }
}
