//! The wind-driven gyres of the sea: the Stommel equation for the
//! streamfunction of the transport of the upper ocean, on a grid of at most
//! [`MAX_FACE`] cells on each face.

use std::f64::consts::PI;

use crate::Setup;
use crate::circulation::east_north;
use crate::grid::{Grid, Vector, add, cross, dot, scale};
use crate::ops::tangent_part;
use crate::sparse_lu::SparseLu;

/// The largest face size of the grid of the gyres.
pub const MAX_FACE: usize = 128;
/// The rate of the linear bottom friction of the barotropic flow, in 1/s,
/// at the depth [`GILL_DEPTH_M`]: the eddy viscosity of 0.1 m²/s of the
/// model of the circumpolar current of Gill (1968), as the friction
/// √(A f / 2) / H of a bottom Ekman layer, with f = 1.26e-4 1/s at 60° S
/// and a depth H of 4000 m. At the depth H of an edge, the friction is
/// this rate times 4000 m / H.
const BOTTOM_FRICTION: f64 = 6.3e-7;
const GILL_DEPTH_M: f64 = 4000.0;
/// The least depth of the friction, in m: the depth of the bottom Ekman
/// layer √(2 A / f) of the same viscosity.
const MIN_DEPTH_M: f64 = 40.0;
const MAX_ITERATIONS: usize = 4000;
const TOLERANCE: f64 = 1e-6;
const WATER_DENSITY: f64 = 1025.0;
const NONE: u32 = u32::MAX;
/// The mark of a landmass of the model that takes the local streamfunction.
const LOCAL: u32 = 1 << 31;

/// The face size of the grid of the gyres of a model at face size `n`:
/// that of the model below 64, and [`MAX_FACE`] from 64.
pub fn face_size(n: usize) -> usize {
    if n < 64 { n } else { MAX_FACE }
}

/// The least friction of the gyres on a grid of face size `m`, in 1/s:
/// the friction whose boundary layer at the equator, r / β, is half a cell
/// wide. With central differences, a boundary layer narrower than that
/// oscillates (a cell Péclet number above 2, Patankar 1980).
fn least_friction(setup: &Setup, m: usize) -> f64 {
    let dx = setup.radius_m * PI / 2.0 / m as f64;
    let beta = 2.0 * setup.omega.abs() / setup.radius_m;
    beta * dx / 2.0
}

/// The friction of the gyres through an edge of depth `depth_m`, in 1/s:
/// the bottom friction √(A f / 2) / H of Gill (1968) at that depth, and at
/// least the friction `least`.
fn friction(depth_m: f64, least: f64) -> f64 {
    (BOTTOM_FRICTION * GILL_DEPTH_M / depth_m.max(MIN_DEPTH_M)).max(least)
}

/// The solver of the gyres, with its grid.
pub struct Gyres {
    grid: Grid,
    land: Vec<bool>,
    /// The cell of the grid of the gyres that holds each cell of the model,
    /// if the grid of the gyres is not finer than the grid of the model.
    parent: Vec<u32>,
    /// The cell of the model that holds each cell of the grid of the gyres,
    /// if the grid of the gyres is finer.
    owner: Vec<u32>,
    /// The unknown of each cell: its own index for a sea cell, the index
    /// of its island for a land cell, or [`NONE`] for the land of the
    /// largest landmass, whose streamfunction is 0.
    node: Vec<u32>,
    /// The edges between each island and the sea: the land cell and the
    /// slot of the edge.
    shores: Vec<Vec<(u32, u8)>>,
    /// The operator: the diagonal of each unknown, the weight of each edge
    /// of a sea cell, and the weight of each shore of an island.
    diag: Vec<f64>,
    coef: Vec<[f64; 4]>,
    shore_coef: Vec<Vec<f64>>,
    /// The sea cells of the model with a corner on a coast, in order: the
    /// cell, and for the start and the end of each edge, a land cell of the
    /// model at that corner or [`NONE`].
    coast: Vec<(u32, [u32; 8])>,
    /// The unknown of the landmass of each land cell of a model that is
    /// finer than the grid of the gyres, so that each landmass of the model
    /// has one streamfunction.
    fine_node: Vec<u32>,
    /// The unknowns: the streamfunction of each sea cell, then the
    /// constant of each island.
    x: Vec<f64>,
    /// The row of each unknown in the factored system, or [`NONE`] for a
    /// land cell.
    row: Vec<u32>,
    /// The sparse LU factors of the operator, if it has them.
    lu: Option<SparseLu>,
    /// The right side of the factored system, then its solution, and the
    /// work buffer of the solve.
    b: Vec<f64>,
    work: Vec<f64>,
    /// The streamfunction of each cell, with the constant of its island on
    /// land.
    psi: Vec<f64>,
    stress: Vec<Vector>,
    weight: Vec<f64>,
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
        Self::with_factor_limit(fine, setup, factor_bytes(fine.n()))
    }

    /// [`Gyres::new`] with the LU factors only if they and the buffers of
    /// their factorization and their solve fit in `max_bytes`.
    pub fn with_factor_limit(fine: &Grid, setup: &Setup, max_bytes: u64) -> Gyres {
        let m = face_size(fine.n());
        let grid = Grid::new(m);
        let k = grid.len();
        let (parent, owner, land): (Vec<u32>, Vec<u32>, Vec<bool>) = if m <= fine.n() {
            let ratio = fine.n() / m;
            let parent: Vec<u32> = (0..fine.len())
                .map(|i| {
                    let (face, x, y) = fine.face_xy(i);
                    grid.index(face, x / ratio, y / ratio) as u32
                })
                .collect();
            let mut count = vec![0usize; k];
            for (i, &p) in parent.iter().enumerate() {
                if !setup.land[i] {
                    count[p as usize] += 1;
                }
            }
            // A cell of the gyres is sea if at least half of its cells are.
            let land = count.iter().map(|&c| 2 * c < ratio * ratio).collect();
            (parent, Vec::new(), land)
        } else {
            let ratio = m / fine.n();
            let owner: Vec<u32> = (0..k)
                .map(|g| {
                    let (face, x, y) = grid.face_xy(g);
                    fine.index(face, x / ratio, y / ratio) as u32
                })
                .collect();
            let land = owner.iter().map(|&o| setup.land[o as usize]).collect();
            (Vec::new(), owner, land)
        };
        // The mean depth of the sea of each cell of the gyres.
        let depth: Vec<f64> = if m <= fine.n() {
            let mut sum = vec![(0.0, 0usize); k];
            for (i, &p) in parent.iter().enumerate() {
                if !setup.land[i] {
                    sum[p as usize].0 += setup.sea_depth_m[i];
                    sum[p as usize].1 += 1;
                }
            }
            sum.iter().map(|&(d, c)| d / c.max(1) as f64).collect()
        } else {
            owner
                .iter()
                .map(|&o| setup.sea_depth_m[o as usize])
                .collect()
        };
        let (node, shores) = islands(&grid, &land);
        let islands = shores.len();
        let a = setup.radius_m;
        let omega = setup.omega;
        let least = least_friction(setup, m);
        // The weight of the edge `e` of the cell `i` in the row of `i`
        // times the area of `i`. The depth of an edge between two sea cells
        // is that of the shallower one, and the depth of an edge on a coast
        // is that of its sea cell.
        let weight = |i: usize, e: &crate::grid::Edge| -> f64 {
            let j = e.neighbor as usize;
            let h = match (land[i], land[j]) {
                (false, false) => depth[i].min(depth[j]),
                (false, true) => depth[i],
                (true, _) => depth[j],
            };
            let friction = friction(h, least);
            let c = grid.center(i);
            let (east, _) = east_north(c);
            let beta = 2.0 * omega * (1.0 - c[2] * c[2]).max(0.0).sqrt() / a;
            friction * e.length / (e.distance * a * a)
                + beta * e.length * dot(e.normal, east) / (2.0 * a)
        };
        let mut diag = vec![0.0; k + islands];
        let mut coef = vec![[0.0; 4]; k];
        for i in 0..k {
            if land[i] {
                continue;
            }
            let area = grid.area(i);
            for (slot, e) in grid.edges(i).iter().enumerate() {
                let w = weight(i, e) / area;
                diag[i] += w;
                if node[e.neighbor as usize] != NONE {
                    coef[i][slot] = -w;
                }
            }
        }
        // The row of an island is the sum of the rows of its cells times
        // their areas: the circulation of the momentum equation around its
        // coast, which keeps the pressure single-valued (Kelvin's condition
        // of Godfrey 1989 and Pedlosky et al. 1997).
        let mut shore_coef = vec![Vec::new(); islands];
        for (s, list) in shores.iter().enumerate() {
            for &(cell, slot) in list {
                let e = &grid.edges(cell as usize)[slot as usize];
                let w = weight(cell as usize, e);
                diag[k + s] += w;
                shore_coef[s].push(-w);
            }
        }
        let fine_node = if m >= fine.n() {
            Vec::new()
        } else {
            fine_nodes(fine, setup, &grid, &node)
        };
        let (row, lu) = factor(
            &grid,
            &land,
            &node,
            &shores,
            &diag,
            &coef,
            &shore_coef,
            max_bytes,
        );
        let unknowns = lu.as_ref().map_or(0, SparseLu::len);
        // BiCGSTAB needs its buffers only without the factors, and a world
        // with no land needs neither.
        let zeros = |used: bool| {
            if used {
                vec![0.0; k + islands]
            } else {
                Vec::new()
            }
        };
        let iterative = lu.is_none() && land.iter().any(|&l| l);
        Gyres {
            land,
            parent,
            owner,
            node,
            shores,
            diag,
            coef,
            shore_coef,
            coast: coast_corners(fine, setup),
            fine_node,
            x: zeros(true),
            row,
            lu,
            b: vec![0.0; unknowns],
            work: vec![0.0; unknowns],
            psi: vec![0.0; k],
            stress: vec![[0.0; 3]; k],
            weight: vec![0.0; k],
            rhs: zeros(true),
            r: zeros(iterative),
            r0: zeros(iterative),
            p: zeros(iterative),
            v: zeros(iterative),
            s: zeros(iterative),
            t: zeros(iterative),
            y: zeros(iterative),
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
    /// gyres. Returns whether it has.
    pub fn set_streamfunction(&mut self, psi: &[f64]) -> bool {
        let fits = psi.len() == self.psi.len();
        if fits {
            self.psi.copy_from_slice(psi);
            for (i, &node) in self.node.iter().enumerate() {
                if node != NONE {
                    self.x[node as usize] = psi[i];
                }
            }
        }
        fits
    }

    pub fn iterations(&self) -> usize {
        self.iterations
    }

    /// Solves the streamfunction from the wind stress of each cell of the
    /// model, in N/m², from the streamfunction of the last solve.
    pub fn solve(&mut self, fine: &Grid, setup: &Setup, stress: &[Vector]) {
        let k = self.grid.len();
        if self.owner.is_empty() {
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
        } else {
            for (g, &o) in self.owner.iter().enumerate() {
                self.stress[g] = tangent_part(stress[o as usize], self.grid.center(g));
            }
        }
        // The curl of the stress, with the sign of the system, times the
        // area of each cell.
        let a = setup.radius_m;
        let circulation = |i: usize, e: &crate::grid::Edge| -> f64 {
            let c = self.grid.center(i);
            let tau = scale(add(self.stress[i], self.stress[e.neighbor as usize]), 0.5);
            -e.length * dot(tau, cross(c, e.normal)) / (a * WATER_DENSITY)
        };
        self.rhs.fill(0.0);
        for i in 0..k {
            if self.land[i] {
                continue;
            }
            let sum: f64 = self.grid.edges(i).iter().map(|e| circulation(i, e)).sum();
            self.rhs[i] = sum / self.grid.area(i);
        }
        for (s, list) in self.shores.iter().enumerate() {
            self.rhs[k + s] = list
                .iter()
                .map(|&(cell, slot)| {
                    circulation(
                        cell as usize,
                        &self.grid.edges(cell as usize)[slot as usize],
                    )
                })
                .sum();
        }
        self.iterations = if self.lu.is_some() {
            self.direct()
        } else {
            self.bicgstab()
        };
        for (i, &node) in self.node.iter().enumerate() {
            self.psi[i] = if node == NONE {
                0.0
            } else {
                self.x[node as usize]
            };
        }
    }

    /// The transport out of each cell of the model through each edge, in
    /// m³/s, of the flow with no wind and the vorticity source `forcing`
    /// of each cell of the model, in m/s²: the solution of
    /// ∇·(r ∇ψ) + β ∂ψ/∂x = −forcing with the friction and the coasts of
    /// the gyres. The streamfunction of the gyres does not change.
    pub fn forced_transport(
        &mut self,
        fine: &Grid,
        setup: &Setup,
        forcing: &[f64],
        out: &mut [[f64; 4]],
    ) {
        let k = self.grid.len();
        self.rhs.fill(0.0);
        if self.owner.is_empty() {
            for (i, &p) in self.parent.iter().enumerate() {
                self.rhs[p as usize] += forcing[i] * fine.area(i);
            }
            for g in 0..k {
                self.rhs[g] /= self.grid.area(g);
            }
        } else {
            for (g, &o) in self.owner.iter().enumerate() {
                self.rhs[g] = forcing[o as usize];
            }
        }
        for g in 0..k {
            if self.land[g] {
                self.rhs[g] = 0.0;
            }
        }
        let (x, psi) = (self.x.clone(), self.psi.clone());
        self.x.fill(0.0);
        if self.lu.is_some() {
            self.direct();
        } else {
            self.bicgstab();
        }
        for (i, &node) in self.node.iter().enumerate() {
            self.psi[i] = if node == NONE {
                0.0
            } else {
                self.x[node as usize]
            };
        }
        self.edge_transport(fine, setup, out);
        self.x = x;
        self.psi = psi;
    }

    /// The constant of the streamfunction on the land of each island, in
    /// m³/s, and the number of its cells. The largest landmass has 0 and is
    /// not in the list.
    pub fn islands(&self) -> Vec<(f64, usize)> {
        let k = self.grid.len();
        let mut count = vec![0; self.shores.len()];
        for &node in &self.node {
            if node != NONE && node as usize >= k {
                count[node as usize - k] += 1;
            }
        }
        (0..self.shores.len())
            .map(|s| (self.x[k + s], count[s]))
            .collect()
    }

    /// The grid of the gyres.
    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    /// The streamfunction at the unit vector `p`: the mean of the cells of
    /// the gyres within two edges of the cell of `p`, with weights that fall
    /// to 0 at the distance of one cell. The weights of the cells further
    /// away are 0, so the value is continuous in `p`.
    pub fn psi_at(&self, p: Vector) -> f64 {
        let g = &self.grid;
        let own = g.cell_of(p);
        let mut block = [own as u32; 13];
        let mut count = 1;
        for e in g.edges(own) {
            for c in std::iter::once(e.neighbor)
                .chain(g.edges(e.neighbor as usize).iter().map(|f| f.neighbor))
            {
                if !block[..count].contains(&c) && count < block.len() {
                    block[count] = c;
                    count += 1;
                }
            }
        }
        let radius = PI / 2.0 / g.n() as f64;
        let (mut sum, mut total) = (0.0, 0.0);
        for &c in &block[..count] {
            let dist = dot(p, g.center(c as usize)).clamp(-1.0, 1.0).acos();
            let w = (1.0 - dist / radius).max(0.0);
            sum += w * self.psi[c as usize];
            total += w;
        }
        if total > 0.0 {
            sum / total
        } else {
            self.psi[own]
        }
    }

    /// The transport of the upper ocean out of each cell of the model
    /// through each of its edges, in m³/s: the streamfunction at the start
    /// of the edge minus the one at its end. The transports of a cell sum to
    /// 0, so the flow has no divergence however narrow its currents are.
    /// 0 through a coast.
    pub fn edge_transport(&mut self, fine: &Grid, setup: &Setup, out: &mut [[f64; 4]]) {
        let mut coast = self.coast.iter().peekable();
        for (i, row) in out.iter_mut().enumerate() {
            *row = [0.0; 4];
            if setup.land[i] {
                continue;
            }
            let corners = match coast.peek() {
                Some((cell, corners)) if *cell as usize == i => {
                    coast.next();
                    Some(corners)
                }
                _ => None,
            };
            let c = fine.center(i);
            for (k, e) in fine.edges(i).iter().enumerate() {
                if setup.land[e.neighbor as usize] {
                    continue;
                }
                let mid = crate::grid::normalize(add(c, e.mid_offset));
                // Along the edge, with the outward normal to the right of
                // the direction of travel seen from outside the sphere.
                let along = crate::grid::normalize(cross(mid, e.normal));
                let half = e.length / 2.0;
                let start = add(scale(mid, half.cos()), scale(along, -half.sin()));
                let end = add(scale(mid, half.cos()), scale(along, half.sin()));
                // A corner on a coast takes the constant of its land, so no
                // water flows through the coast.
                let at = |p: Vector, land: u32| -> f64 {
                    if land == NONE {
                        self.psi_at(p)
                    } else {
                        self.land_psi(fine, land as usize)
                    }
                };
                let (a0, a1) = corners.map_or((NONE, NONE), |c| (c[2 * k], c[2 * k + 1]));
                row[k] = at(start, a0) - at(end, a1);
            }
        }
    }

    /// The streamfunction of the land cell `cell` of the model: that of its
    /// landmass, or of the cell of the gyres at its center, or of a land
    /// cell next to it if that cell is sea.
    fn land_psi(&self, fine: &Grid, cell: usize) -> f64 {
        if !self.fine_node.is_empty() {
            let node = self.fine_node[cell];
            return if node == NONE {
                0.0
            } else if node & LOCAL != 0 {
                self.psi_at(fine.center((node & !LOCAL) as usize))
            } else {
                self.x[node as usize]
            };
        }
        let g = self.grid.cell_of(fine.center(cell));
        if self.land[g] {
            return self.psi[g];
        }
        self.grid
            .edges(g)
            .iter()
            .map(|e| e.neighbor as usize)
            .find(|&j| self.land[j])
            .map_or(self.psi[g], |j| self.psi[j])
    }

    /// The bytes of the LU factors, the rows, and the buffers of the solve,
    /// or `None` without factors. [`factor_bytes`] bounds them.
    pub fn factor_heap_bytes(&self) -> Option<u64> {
        self.lu.as_ref().map(|lu| {
            lu.heap_bytes()
                + self.row.capacity() as u64 * 4
                + (self.b.capacity() + self.work.capacity()) as u64 * 8
        })
    }

    /// Drops the factors, so that each later solve uses BiCGSTAB.
    pub fn use_bicgstab(&mut self) {
        self.lu = None;
        self.row = Vec::new();
        self.b = Vec::new();
        self.work = Vec::new();
        let n = self.x.len();
        for buffer in [
            &mut self.r,
            &mut self.r0,
            &mut self.p,
            &mut self.v,
            &mut self.s,
            &mut self.t,
            &mut self.y,
        ] {
            buffer.resize(n, 0.0);
        }
    }

    /// Solves the system with the LU factors. Returns 1, the count of the
    /// solves.
    fn direct(&mut self) -> usize {
        let Some(lu) = &self.lu else {
            return 0;
        };
        for (u, &r) in self.row.iter().enumerate() {
            if r != NONE {
                self.b[r as usize] = self.rhs[u];
            }
        }
        lu.solve(&mut self.b, &mut self.work);
        for (u, &r) in self.row.iter().enumerate() {
            if r != NONE {
                self.x[u] = self.b[r as usize];
            }
        }
        1
    }

    /// BiCGSTAB with a Jacobi preconditioner. Returns the iterations.
    fn bicgstab(&mut self) -> usize {
        let grid = &self.grid;
        let land = &self.land;
        let node = &self.node;
        let shores = &self.shores;
        let shore_coef = &self.shore_coef;
        let k = grid.len();
        let n = k + shores.len();
        let apply = |coef: &[[f64; 4]], diag: &[f64], x: &[f64], out: &mut [f64]| {
            for i in 0..k {
                if land[i] {
                    out[i] = 0.0;
                    continue;
                }
                let mut v = diag[i] * x[i];
                for (e, w) in grid.edges(i).iter().zip(coef[i]) {
                    if w != 0.0 {
                        v += w * x[node[e.neighbor as usize] as usize];
                    }
                }
                out[i] = v;
            }
            for (s, list) in shores.iter().enumerate() {
                let mut v = diag[k + s] * x[k + s];
                for (&(cell, slot), w) in list.iter().zip(&shore_coef[s]) {
                    let j = grid.edges(cell as usize)[slot as usize].neighbor as usize;
                    v += w * x[j];
                }
                out[k + s] = v;
            }
        };
        let pre = |diag: &[f64], x: &[f64], out: &mut [f64]| {
            for i in 0..n {
                out[i] = if i < k && land[i] {
                    0.0
                } else {
                    x[i] / diag[i]
                };
            }
        };
        let dotp = |a: &[f64], b: &[f64]| -> f64 { a.iter().zip(b).map(|(x, y)| x * y).sum() };
        let norm_b = dotp(&self.rhs, &self.rhs).sqrt();
        // With no coast, the streamfunction has no boundary and no gyres.
        if norm_b == 0.0 || !land.iter().any(|&l| l) {
            self.x.fill(0.0);
            return 0;
        }
        apply(&self.coef, &self.diag, &self.x, &mut self.v);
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
                self.x[i] += alpha * self.y[i];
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
                self.x[i] += omega * self.y[i];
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
            &self.b,
            &self.work,
            &self.diag,
            &self.x,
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
        let vectors = self.stress.capacity();
        let coast = self.coast.capacity() * 36 + self.fine_node.capacity() * 4;
        let shores: usize = self.shores.iter().map(|s| s.capacity() * 8).sum::<usize>()
            + self
                .shore_coef
                .iter()
                .map(|s| s.capacity() * 8)
                .sum::<usize>()
            + (self.shores.capacity() + self.shore_coef.capacity()) * 24;
        self.grid.heap_bytes()
            + self.lu.as_ref().map_or(0, SparseLu::heap_bytes)
            + self.row.capacity() as u64 * 4
            + (f64s * 8 + vectors * 24 + self.coef.capacity() * 32 + shores + coast) as u64
            + self.land.capacity() as u64
            + (self.parent.capacity() + self.owner.capacity() + self.node.capacity()) as u64 * 4
    }
}

/// The row of each unknown in the system of the gyres, and the sparse LU
/// factors of the system, or no rows and no factors. An island sits at the mean of the centers of its
/// shore cells for the ordering. No factors for a world with no land, whose
/// system has no boundary, or if the factors, the rows, and the buffers of
/// the solve would take more than `max_bytes`.
#[allow(clippy::too_many_arguments)]
fn factor(
    grid: &Grid,
    land: &[bool],
    node: &[u32],
    shores: &[Vec<(u32, u8)>],
    diag: &[f64],
    coef: &[[f64; 4]],
    shore_coef: &[Vec<f64>],
    max_bytes: u64,
) -> (Vec<u32>, Option<SparseLu>) {
    let k = grid.len();
    if !land.iter().any(|&l| l) {
        return (Vec::new(), None);
    }
    let mut row = vec![NONE; k + shores.len()];
    let mut count = 0u32;
    for (u, slot) in row.iter_mut().enumerate() {
        if u >= k || !land[u] {
            *slot = count;
            count += 1;
        }
    }
    let mut rows: Vec<Vec<(u32, f64)>> = Vec::with_capacity(count as usize);
    let mut points = Vec::with_capacity(count as usize);
    for i in 0..k {
        if land[i] {
            continue;
        }
        let mut list = vec![(row[i], diag[i])];
        for (e, &w) in grid.edges(i).iter().zip(&coef[i]) {
            if w != 0.0 {
                list.push((row[node[e.neighbor as usize] as usize], w));
            }
        }
        rows.push(list);
        points.push(grid.center(i));
    }
    for (s, list) in shores.iter().enumerate() {
        let mut entries = vec![(row[k + s], diag[k + s])];
        let mut sum = [0.0; 3];
        for (&(cell, slot), &w) in list.iter().zip(&shore_coef[s]) {
            let j = grid.edges(cell as usize)[slot as usize].neighbor as usize;
            entries.push((row[j], w));
            sum = add(sum, grid.center(j));
        }
        rows.push(entries);
        points.push(scale(sum, 1.0 / list.len().max(1) as f64));
    }
    // The rows, and the right side and the work buffer of the solve.
    let used = row.len() as u64 * 4 + u64::from(count) * 16;
    match SparseLu::new(rows, points, max_bytes.saturating_sub(used)) {
        Some(lu) => (row, Some(lu)),
        None => (Vec::new(), None),
    }
}

/// The two ends of the edge `e` of the cell at `c`.
fn edge_ends(c: Vector, e: &crate::grid::Edge) -> (Vector, Vector) {
    let mid = crate::grid::normalize(add(c, e.mid_offset));
    let along = crate::grid::normalize(cross(mid, e.normal));
    let half = e.length / 2.0;
    (
        add(scale(mid, half.cos()), scale(along, -half.sin())),
        add(scale(mid, half.cos()), scale(along, half.sin())),
    )
}

/// The unknown of the landmass of each land cell of the model `fine`: the
/// island that most of its cells fall in on the grid of the gyres, or
/// [`NONE`] for the largest landmass and for sea, or [`LOCAL`] and a cell of
/// the landmass.
fn fine_nodes(fine: &Grid, setup: &Setup, grid: &Grid, node: &[u32]) -> Vec<u32> {
    let n = fine.len();
    let k = grid.len() as u32;
    let mut out = vec![NONE; n];
    let mut seen = vec![false; n];
    let mut stack = Vec::new();
    for start in 0..n {
        if !setup.land[start] || seen[start] {
            continue;
        }
        let mut cells = Vec::new();
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            cells.push(i);
            for j in touching(fine, i) {
                if setup.land[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        // The unknowns of the land cells of the gyres under the landmass:
        // an island, or NONE for the largest landmass.
        let mut count: Vec<(u32, usize)> = Vec::new();
        for &i in &cells {
            let g = node[grid.cell_of(fine.center(i))];
            if g == NONE || g >= k {
                match count.iter_mut().find(|(key, _)| *key == g) {
                    Some((_, c)) => *c += 1,
                    None => count.push((g, 1)),
                }
            }
        }
        // A landmass with no land of the gyres under it takes the local
        // streamfunction at its first cell.
        let best = count
            .iter()
            .max_by_key(|(_, c)| *c)
            .map_or(LOCAL | cells[0] as u32, |(key, _)| *key);
        for &i in &cells {
            out[i] = best;
        }
    }
    out
}

/// The sea cells of the model with a corner on a coast, and a land cell at
/// each such corner. The cells at a corner are those that hold the points a
/// quarter of a cell away from it, in eight directions.
fn coast_corners(fine: &Grid, setup: &Setup) -> Vec<(u32, [u32; 8])> {
    let step = PI / 2.0 / fine.n() as f64 / 4.0;
    let land_at = |p: Vector| -> u32 {
        let helper = if p[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let e1 = crate::grid::normalize(cross(helper, p));
        let e2 = cross(p, e1);
        for (x, y) in [
            (1.0, 0.0),
            (-1.0, 0.0),
            (0.0, 1.0),
            (0.0, -1.0),
            (1.0, 1.0),
            (1.0, -1.0),
            (-1.0, 1.0),
            (-1.0, -1.0),
        ] {
            let q = crate::grid::normalize(add(p, add(scale(e1, x * step), scale(e2, y * step))));
            let cell = fine.cell_of(q);
            if setup.land[cell] {
                return cell as u32;
            }
        }
        NONE
    };
    let mut out = Vec::new();
    for i in 0..fine.len() {
        if setup.land[i] {
            continue;
        }
        let near = fine.edges(i).iter().any(|e| {
            let j = e.neighbor as usize;
            setup.land[j]
                || fine
                    .edges(j)
                    .iter()
                    .any(|f| setup.land[f.neighbor as usize])
        });
        if !near {
            continue;
        }
        let c = fine.center(i);
        let mut corners = [NONE; 8];
        for (k, e) in fine.edges(i).iter().enumerate() {
            let (start, end) = edge_ends(c, e);
            corners[2 * k] = land_at(start);
            corners[2 * k + 1] = land_at(end);
        }
        if corners.iter().any(|&c| c != NONE) {
            out.push((i as u32, corners));
        }
    }
    out
}

/// An allowance for the shores of the islands of the gyres of a model at
/// face size `n`, in bytes: one edge of 16 bytes for every second cell of
/// the gyres, and the corners on a coast of one in each 4.5 cells of the
/// model.
pub fn shore_bytes(n: usize) -> u64 {
    (crate::grid::FACES * face_size(n).pow(2)) as u64 * 8 + (crate::grid::FACES * n * n) as u64 * 8
}

/// An allowance for the LU factors of the gyres of a model at face size
/// `n`, the buffers of their factorization, and the buffers of their solve,
/// in bytes. The factors grow as `m² log m` on a grid of face size `m`. A
/// world of sea with one small landmass needs about 136 log₂ m bytes for
/// each cell of the gyres, and the Earth about 75 log₂ m. The buffers need
/// about 185 bytes for each cell. Larger factors are not made, and BiCGSTAB
/// solves the system.
pub fn factor_bytes(n: usize) -> u64 {
    let m = face_size(n);
    (crate::grid::FACES * m * m) as u64 * (150 * u64::from(m.ilog2()) + 200)
}

/// The cells that share an edge or a corner with the cell `i`. Two land
/// cells that touch at a corner belong to one landmass, because no water
/// flows through a corner.
fn touching(grid: &Grid, i: usize) -> Vec<usize> {
    let near: Vec<usize> = grid.edges(i).iter().map(|e| e.neighbor as usize).collect();
    let mut out = near.clone();
    for (x, &a) in near.iter().enumerate() {
        for &b in &near[x + 1..] {
            for e in grid.edges(a) {
                let c = e.neighbor as usize;
                if c != i
                    && !out.contains(&c)
                    && grid.edges(b).iter().any(|f| f.neighbor as usize == c)
                {
                    out.push(c);
                }
            }
        }
    }
    out
}

/// The land cells of each landmass that is not the largest, as one unknown
/// each after the `grid.len()` cells, and the edges between each of them and
/// the sea.
fn islands(grid: &Grid, land: &[bool]) -> (Vec<u32>, Vec<Vec<(u32, u8)>>) {
    let k = grid.len();
    let mut mass = vec![NONE; k];
    let mut sizes = Vec::new();
    let mut stack = Vec::new();
    for start in 0..k {
        if !land[start] || mass[start] != NONE {
            continue;
        }
        let id = sizes.len() as u32;
        let mut size = 0;
        mass[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            size += 1;
            for j in touching(grid, i) {
                if land[j] && mass[j] == NONE {
                    mass[j] = id;
                    stack.push(j);
                }
            }
        }
        sizes.push(size);
    }
    let largest = (0..sizes.len()).max_by_key(|&m| (sizes[m], usize::MAX - m));
    // The index of each landmass among the islands.
    let mut index = vec![NONE; sizes.len()];
    let mut count = 0;
    for (m, slot) in index.iter_mut().enumerate() {
        if Some(m) != largest {
            *slot = count;
            count += 1;
        }
    }
    let mut shores = vec![Vec::new(); count as usize];
    let node = (0..k)
        .map(|i| {
            if !land[i] {
                return i as u32;
            }
            let s = index[mass[i] as usize];
            if s == NONE {
                return NONE;
            }
            for (slot, e) in grid.edges(i).iter().enumerate() {
                if !land[e.neighbor as usize] {
                    shores[s as usize].push((i as u32, slot as u8));
                }
            }
            k as u32 + s
        })
        .collect();
    (node, shores)
}

/// The heap bytes of the gyres of a model at face size `n`, without the
/// shores of the islands.
pub fn bytes(n: usize) -> u64 {
    let m = face_size(n);
    let k = (crate::grid::FACES * m * m) as u64;
    let cells = (crate::grid::FACES * n * n) as u64;
    // The grid, the land, the node, the row, the operator, the stress, and
    // the f64 buffers. The buffers of the solve are in [`factor_bytes`].
    let per = Grid::bytes_per_cell() + 1 + 4 + 4 + 32 + 24 + 5 * 8;
    // The parent of each cell of the model, or the owner of each cell of
    // the gyres.
    let map = if m <= n { cells } else { k };
    k * per + map * 4
}
