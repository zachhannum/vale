//! The shallow-water equations on the C-grid of [`Mesh`], in the vector
//! invariant form: the model of one level of the core. Two time schemes:
//! the three-stage Runge–Kutta scheme of Wicker and Skamarock (2002), and
//! the third-order Adams–Bashforth scheme for the slow terms with the
//! implicit scheme AI2* (3/4, 0, 1/4) for the linear gravity waves
//! (Durran and Blossey 2012), with one Helmholtz solve for each step.

use crate::dycore::Mesh;
use crate::dycore::horizontal::{
    self, Transport, Work, covariant_to_cells, divergence, gradient, helmholtz_stencil, normal_wind,
};
use crate::grid::{Grid, Vector, dot};
use crate::solver::Solver;

/// The equations on a sphere of radius `a`.
pub struct ShallowWater {
    pub grid: Grid,
    pub mesh: Mesh,
    pub a: f64,
    pub g: f64,
    /// The Coriolis parameter at the vertices.
    pub f: Vec<f64>,
    /// The height of the ground at the cells.
    pub hs: Vec<f64>,
    work: Work,
    bernoulli: Vec<f64>,
    grad: Vec<f64>,
    cor: Vec<f64>,
}

/// A state: the depth at the cells and the covariant wind at the edges.
#[derive(Clone, Debug)]
pub struct State {
    pub h: Vec<f64>,
    pub u: Vec<f64>,
}

impl ShallowWater {
    /// The planet rotates at `omega` about `axis`.
    pub fn new(grid: &Grid, a: f64, g: f64, omega: f64, axis: Vector, hs: Vec<f64>) -> Self {
        let mesh = Mesh::new(grid);
        let f = crate::dycore::cases::coriolis(&mesh, omega, axis);
        ShallowWater {
            work: Work::new(&mesh),
            bernoulli: vec![0.0; mesh.cells],
            grad: vec![0.0; mesh.edges],
            cor: vec![0.0; mesh.edges],
            grid: grid.clone(),
            mesh,
            a,
            g,
            f,
            hs,
        }
    }

    /// The tendencies `dh` and `du` of the whole equations. Leaves the
    /// diagnostics of `u` in the work buffers.
    pub fn tendency(&mut self, h: &[f64], u: &[f64], dh: &mut [f64], du: &mut [f64]) {
        let mesh = &self.mesh;
        self.work.diagnose(mesh, self.a, &self.f, h, u);
        divergence(mesh, self.a, &self.work.flux, dh);
        for d in dh.iter_mut() {
            *d = -*d;
        }
        for (i, b) in self.bernoulli.iter_mut().enumerate() {
            *b = self.work.kinetic[i] + self.g * (h[i] + self.hs[i]);
        }
        gradient(mesh, self.a, &self.bernoulli, &mut self.grad);
        horizontal::vorticity_term(mesh, &self.work.q, &self.work.flux_cell, &mut self.cor);
        for e in 0..mesh.edges {
            du[e] = self.cor[e] - self.grad[e];
        }
    }

    /// One step of the Runge–Kutta scheme.
    pub fn rk3_step(&mut self, s: &mut State, dt: f64) {
        let (nc, ne) = (self.mesh.cells, self.mesh.edges);
        let (mut dh, mut du) = (vec![0.0; nc], vec![0.0; ne]);
        let mut t = State {
            h: vec![0.0; nc],
            u: vec![0.0; ne],
        };
        let (h0, u0) = (s.h.clone(), s.u.clone());
        self.tendency(&h0, &u0, &mut dh, &mut du);
        for (t, (a, d)) in t.h.iter_mut().zip(h0.iter().zip(&dh)) {
            *t = a + dt / 3.0 * d;
        }
        for (t, (a, d)) in t.u.iter_mut().zip(u0.iter().zip(&du)) {
            *t = a + dt / 3.0 * d;
        }
        self.tendency(&t.h, &t.u, &mut dh, &mut du);
        for (t, (a, d)) in t.h.iter_mut().zip(h0.iter().zip(&dh)) {
            *t = a + dt / 2.0 * d;
        }
        for (t, (a, d)) in t.u.iter_mut().zip(u0.iter().zip(&du)) {
            *t = a + dt / 2.0 * d;
        }
        self.tendency(&t.h, &t.u, &mut dh, &mut du);
        for (s, (a, d)) in s.h.iter_mut().zip(h0.iter().zip(&dh)) {
            *s = a + dt * d;
        }
        for (s, (a, d)) in s.u.iter_mut().zip(u0.iter().zip(&du)) {
            *s = a + dt * d;
        }
    }

    /// The total energy, with the potential energy of the ground removed.
    pub fn energy(&mut self, s: &State) -> f64 {
        covariant_to_cells(&self.mesh, &s.u, &mut self.work.v);
        let mut sum = 0.0;
        for i in 0..self.mesh.cells {
            let v = self.work.v[i];
            let top = s.h[i] + self.hs[i];
            let e = 0.5 * s.h[i] * dot(v, v) + 0.5 * self.g * (top * top - self.hs[i] * self.hs[i]);
            sum += self.mesh.cell_area[i] * e;
        }
        sum
    }

    /// The integral of a cell field on the unit sphere.
    pub fn integral(&self, h: &[f64]) -> f64 {
        // Neumaier's sum, so that the error of the sum does not hide the
        // change of the mass.
        let (mut sum, mut lost) = (0.0_f64, 0.0_f64);
        for (h, a) in h.iter().zip(&self.mesh.cell_area) {
            let x = h * a;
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

    /// The relative vorticity at the vertices.
    pub fn vorticity(&self, u: &[f64]) -> Vec<f64> {
        let mut zeta = vec![0.0; self.mesh.vertices];
        horizontal::vorticity(&self.mesh, self.a, u, &mut zeta);
        zeta
    }
}

/// The step length of a test: half the Courant limit of the gravity waves
/// of the fastest cell, with 60 m/s for the wind.
pub fn gravity_step(sw: &ShallowWater, h: &[f64]) -> f64 {
    let dx = sw.a
        * sw.mesh
            .edge_dist
            .iter()
            .cloned()
            .fold(f64::INFINITY, f64::min);
    let hmax = h.iter().cloned().fold(f64::MIN, f64::max);
    0.5 * dx / ((sw.g * hmax).sqrt() + 60.0)
}

/// The number of steps and the step length for `seconds` at about `dt`.
pub fn split(seconds: f64, dt: f64) -> (usize, f64) {
    let steps = (seconds / dt).ceil() as usize;
    (steps, seconds / steps as f64)
}

/// The scheme of Adams–Bashforth for the slow terms and AI2* for the
/// linear terms about a resting depth `h0`.
pub struct SemiImplicit {
    solver: Solver,
    h0: f64,
    /// The slow tendencies of the last steps, the newest first.
    slow: Vec<(Vec<f64>, Vec<f64>)>,
    /// The linear tendencies of the last steps, the newest first.
    linear: Vec<(Vec<f64>, Vec<f64>)>,
    ones: Vec<f64>,
    /// The relative residual of a solve.
    pub tolerance: f64,
    pub max_iterations: usize,
    /// The GMRES iterations of the last step.
    pub iterations: usize,
}

impl SemiImplicit {
    pub fn new(sw: &ShallowWater, h0: f64) -> SemiImplicit {
        SemiImplicit {
            solver: Solver::with_operator(&sw.grid, helmholtz_stencil),
            h0,
            slow: Vec::new(),
            linear: Vec::new(),
            ones: vec![1.0; sw.mesh.cells],
            tolerance: 1e-8,
            max_iterations: 200,
            iterations: 0,
        }
    }

    /// Forgets the history. The next step is a step of the first order.
    pub fn restart(&mut self) {
        self.slow.clear();
        self.linear.clear();
    }

    /// The normal wind of `u`.
    fn normal(sw: &mut ShallowWater, u: &[f64]) -> Vec<f64> {
        covariant_to_cells(&sw.mesh, u, &mut sw.work.v);
        let mut un = vec![0.0; sw.mesh.edges];
        normal_wind(&sw.mesh, u, &sw.work.v, &mut un);
        un
    }

    /// One step of length `dt`.
    pub fn step(&mut self, sw: &mut ShallowWater, s: &mut State, dt: f64) {
        let (nc, ne) = (sw.mesh.cells, sw.mesh.edges);
        let (mut dh, mut du) = (vec![0.0; nc], vec![0.0; ne]);
        sw.tendency(&s.h, &s.u, &mut dh, &mut du);
        // The linear part, from the normal wind of the full tendency.
        let mut lh = vec![0.0; nc];
        let flux: Vec<f64> = sw.work.un.iter().map(|un| self.h0 * un).collect();
        divergence(&sw.mesh, sw.a, &flux, &mut lh);
        for x in lh.iter_mut() {
            *x = -*x;
        }
        let mut lu = vec![0.0; ne];
        gradient(&sw.mesh, sw.a, &s.h, &mut lu);
        for x in lu.iter_mut() {
            *x *= -sw.g;
        }
        for (d, l) in dh.iter_mut().zip(&lh) {
            *d -= l;
        }
        for (d, l) in du.iter_mut().zip(&lu) {
            *d -= l;
        }
        self.slow.insert(0, (dh, du));
        self.slow.truncate(3);
        self.linear.insert(0, (lh, lu));
        self.linear.truncate(2);

        let weights: &[f64] = match self.slow.len() {
            1 => &[1.0],
            2 => &[1.5, -0.5],
            _ => &[23.0 / 12.0, -16.0 / 12.0, 5.0 / 12.0],
        };
        let mut hs = s.h.clone();
        let mut us = s.u.clone();
        for (w, (sh, su)) in weights.iter().zip(&self.slow) {
            for (x, d) in hs.iter_mut().zip(sh) {
                *x += dt * w * d;
            }
            for (x, d) in us.iter_mut().zip(su) {
                *x += dt * w * d;
            }
        }
        // AI2*: the old linear term with 1/4, and 3/4 at the new time. The
        // first step takes the trapezoid rule.
        let (old, beta) = if self.linear.len() == 2 {
            (0.25, 0.75 * dt)
        } else {
            (0.5, 0.5 * dt)
        };
        let (ph, pu) = &self.linear[self.linear.len() - 1];
        for (x, d) in hs.iter_mut().zip(ph) {
            *x += old * dt * d;
        }
        for (x, d) in us.iter_mut().zip(pu) {
            *x += old * dt * d;
        }

        let un = Self::normal(sw, &us);
        let flux: Vec<f64> = un.iter().map(|un| self.h0 * un).collect();
        let mut rhs = vec![0.0; nc];
        divergence(&sw.mesh, sw.a, &flux, &mut rhs);
        for (r, h) in rhs.iter_mut().zip(&hs) {
            *r = h - beta * *r;
        }
        let mut x = s.h.clone();
        let c = beta * beta * sw.g * self.h0 / (sw.a * sw.a);
        let (_, iterations) = self.solver.solve_gmres(
            &sw.grid,
            &self.ones,
            c,
            &self.ones,
            &rhs,
            &mut x,
            self.tolerance,
            self.max_iterations,
        );
        self.iterations = iterations;
        let mut grad = vec![0.0; ne];
        gradient(&sw.mesh, sw.a, &x, &mut grad);
        for (u, (us, g)) in s.u.iter_mut().zip(us.iter().zip(&grad)) {
            *u = us - beta * sw.g * g;
        }
        // The depth from the new wind keeps the mass to rounding.
        let un = Self::normal(sw, &s.u);
        let flux: Vec<f64> = un.iter().map(|un| self.h0 * un).collect();
        divergence(&sw.mesh, sw.a, &flux, &mut rhs);
        for (h, (hs, d)) in s.h.iter_mut().zip(hs.iter().zip(&rhs)) {
            *h = hs - beta * d;
        }
    }
}

/// The advection of a tracer by the mass flux of a level, with the mass
/// that the flux changes, so that a uniform tracer stays uniform:
/// `δp^{n+1} = δp − Δt ∇·F`, `(δp q)^{n+1} = δp q − Δt ∇·(F q_e)`.
pub struct Tracer {
    transport: Transport,
    qe: Vec<f64>,
    flux: Vec<f64>,
    div: Vec<f64>,
}

impl Tracer {
    pub fn new(mesh: &Mesh) -> Tracer {
        Tracer {
            transport: Transport::new(mesh.cells),
            qe: vec![0.0; mesh.edges],
            flux: vec![0.0; mesh.edges],
            div: vec![0.0; mesh.cells],
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// One forward step of the mass `mass` and the mixing ratio `q` by the
    /// flux `flux` per unit length.
    pub fn step(
        &mut self,
        grid: &Grid,
        mesh: &Mesh,
        a: f64,
        flux: &[f64],
        mass: &mut [f64],
        q: &mut [f64],
        dt: f64,
    ) {
        self.transport
            .edge_values(grid, mesh, q, flux, &mut self.qe);
        for ((f, x), q) in self.flux.iter_mut().zip(flux).zip(&self.qe) {
            *f = x * q;
        }
        divergence(mesh, a, &self.flux, &mut self.div);
        for (q, (m, d)) in q.iter_mut().zip(mass.iter().zip(&self.div)) {
            *q = m * *q - dt * d;
        }
        divergence(mesh, a, flux, &mut self.div);
        for ((m, q), d) in mass.iter_mut().zip(q.iter_mut()).zip(&self.div) {
            *m -= dt * d;
            *q /= *m;
        }
    }
}
