//! The horizontal operators of one level of the C-grid, on a sphere of
//! radius `a`. A level has the covariant wind `u` at the edges and a mass
//! `δp` (or a depth) at the cells. The functions take the fields of one
//! level, so a 3D core calls them for each level.

use crate::dycore::Mesh;
use crate::grid::{Grid, Vector, add, cross, dot, scale};
use crate::ops::{self, STENCIL_WIDTH, Stencil};

/// The vector of each cell from the covariant winds of its edges.
pub fn covariant_to_cells(mesh: &Mesh, u: &[f64], out: &mut [Vector]) {
    for (i, out) in out.iter_mut().enumerate() {
        let mut v = [0.0; 3];
        for (k, r) in mesh.rec_cov[i].iter().enumerate() {
            v = add(v, scale(*r, u[mesh.cell_edges[i][k] as usize]));
        }
        *out = v;
    }
}

/// The vector of each cell from the components along the normals of its
/// edges.
pub fn normal_to_cells(mesh: &Mesh, f: &[f64], out: &mut [Vector]) {
    for (i, out) in out.iter_mut().enumerate() {
        let mut v = [0.0; 3];
        for (k, r) in mesh.rec_nrm[i].iter().enumerate() {
            v = add(v, scale(*r, f[mesh.cell_edges[i][k] as usize]));
        }
        *out = v;
    }
}

/// The normal wind of each edge, from the covariant wind and the vectors of
/// the cells: `(u − ts (V̄·s)) / tn`.
pub fn normal_wind(mesh: &Mesh, u: &[f64], v: &[Vector], un: &mut [f64]) {
    for (e, un) in un.iter_mut().enumerate() {
        let [c1, c2] = mesh.edge_cells[e];
        let s = mesh.edge_s[e];
        let along = 0.5 * (dot(v[c1 as usize], s) + dot(v[c2 as usize], s));
        *un = (u[e] - mesh.ts[e] * along) / mesh.tn[e];
    }
}

/// The mean of the two cells of each edge.
pub fn cells_to_edges(mesh: &Mesh, c: &[f64], out: &mut [f64]) {
    for (e, out) in out.iter_mut().enumerate() {
        let [c1, c2] = mesh.edge_cells[e];
        *out = 0.5 * (c[c1 as usize] + c[c2 as usize]);
    }
}

/// The mean of the kite of each vertex.
pub fn cells_to_vertices(mesh: &Mesh, c: &[f64], out: &mut [f64]) {
    for (v, out) in out.iter_mut().enumerate() {
        let mut sum = 0.0;
        for k in 0..4 {
            sum += mesh.vert_weight[v][k] * c[mesh.vert_cells[v][k] as usize];
        }
        *out = sum;
    }
}

/// The divergence of a flux per unit length through the edges, in each cell.
pub fn divergence(mesh: &Mesh, a: f64, flux: &[f64], out: &mut [f64]) {
    for (i, out) in out.iter_mut().enumerate() {
        let mut sum = 0.0;
        for k in 0..4 {
            let e = mesh.cell_edges[i][k] as usize;
            sum += mesh.cell_sign[i][k] * mesh.edge_len[e] * flux[e];
        }
        *out = sum / (mesh.cell_area[i] * a);
    }
}

/// The relative vorticity at each vertex, from the circulation of the
/// covariant wind around the polygon of the cell centers.
pub fn vorticity(mesh: &Mesh, a: f64, u: &[f64], out: &mut [f64]) {
    for (v, out) in out.iter_mut().enumerate() {
        let mut sum = 0.0;
        for k in 0..4 {
            let e = mesh.vert_edges[v][k] as usize;
            sum += mesh.vert_sign[v][k] * u[e] * mesh.edge_dist[e];
        }
        *out = sum / (mesh.vert_area[v] * a);
    }
}

/// The covariant gradient of a cell field along each edge:
/// `(φ_c2 − φ_c1) / (d a)`.
pub fn gradient(mesh: &Mesh, a: f64, phi: &[f64], out: &mut [f64]) {
    for (e, out) in out.iter_mut().enumerate() {
        let [c1, c2] = mesh.edge_cells[e];
        *out = (phi[c2 as usize] - phi[c1 as usize]) / (mesh.edge_dist[e] * a);
    }
}

/// The Coriolis and vorticity term of each edge: the potential vorticity of
/// the edge times the mass flux across it, `q̄ F̃·(m × t)`. `q` is at the
/// vertices, and `f` is the vector of each cell from [`normal_to_cells`].
pub fn vorticity_term(mesh: &Mesh, q: &[f64], f: &[Vector], out: &mut [f64]) {
    for (e, out) in out.iter_mut().enumerate() {
        let [c1, c2] = mesh.edge_cells[e];
        let [v1, v2] = mesh.edge_verts[e];
        let qe = 0.5 * (q[v1 as usize] + q[v2 as usize]);
        let fe = scale(add(f[c1 as usize], f[c2 as usize]), 0.5);
        *out = qe * dot(fe, cross(mesh.edge_mid[e], mesh.edge_t[e]));
    }
}

/// The diagnostics of one level.
pub struct Work {
    /// The vector of each cell.
    pub v: Vec<Vector>,
    /// The normal wind of each edge.
    pub un: Vec<f64>,
    /// The mass flux per unit length through each edge.
    pub flux: Vec<f64>,
    /// The vector of the mass flux of each cell.
    pub flux_cell: Vec<Vector>,
    /// The relative vorticity at the vertices.
    pub zeta: Vec<f64>,
    /// The mass at the vertices.
    pub mass_vert: Vec<f64>,
    /// The potential vorticity at the vertices.
    pub q: Vec<f64>,
    /// The kinetic energy of each cell.
    pub kinetic: Vec<f64>,
    /// The mass at the edges.
    pub mass_edge: Vec<f64>,
}

impl Work {
    pub fn new(mesh: &Mesh) -> Work {
        Work {
            v: vec![[0.0; 3]; mesh.cells],
            un: vec![0.0; mesh.edges],
            flux: vec![0.0; mesh.edges],
            flux_cell: vec![[0.0; 3]; mesh.cells],
            zeta: vec![0.0; mesh.vertices],
            mass_vert: vec![0.0; mesh.vertices],
            q: vec![0.0; mesh.vertices],
            kinetic: vec![0.0; mesh.cells],
            mass_edge: vec![0.0; mesh.edges],
        }
    }

    /// The diagnostics of the wind `u` and the mass at the cells. `f` is the
    /// Coriolis parameter at the vertices.
    pub fn diagnose(&mut self, mesh: &Mesh, a: f64, f: &[f64], mass: &[f64], u: &[f64]) {
        covariant_to_cells(mesh, u, &mut self.v);
        normal_wind(mesh, u, &self.v, &mut self.un);
        cells_to_edges(mesh, mass, &mut self.mass_edge);
        for ((fl, m), un) in self.flux.iter_mut().zip(&self.mass_edge).zip(&self.un) {
            *fl = m * un;
        }
        vorticity(mesh, a, u, &mut self.zeta);
        cells_to_vertices(mesh, mass, &mut self.mass_vert);
        for (v, q) in self.q.iter_mut().enumerate() {
            *q = (self.zeta[v] + f[v]) / self.mass_vert[v];
        }
        normal_to_cells(mesh, &self.flux, &mut self.flux_cell);
        for (k, v) in self.kinetic.iter_mut().zip(&self.v) {
            *k = 0.5 * dot(*v, *v);
        }
    }
}

/// The transport of a tracer by a mass flux: the upwind value at each edge
/// from a linear reconstruction with the Barth–Jespersen limiter.
pub struct Transport {
    gradient: Vec<Vector>,
    limiter: Vec<f64>,
}

impl Transport {
    pub fn new(cells: usize) -> Transport {
        Transport {
            gradient: vec![[0.0; 3]; cells],
            limiter: vec![1.0; cells],
        }
    }

    /// The value of `q` at the midpoint of each edge, from the cell that the
    /// flux leaves.
    pub fn edge_values(
        &mut self,
        grid: &Grid,
        mesh: &Mesh,
        q: &[f64],
        flux: &[f64],
        out: &mut [f64],
    ) {
        ops::gradient(grid, q, &mut self.gradient);
        for (i, phi) in self.limiter.iter_mut().enumerate() {
            *phi = ops::barth_jespersen(grid, q, &self.gradient, i);
        }
        for (e, out) in out.iter_mut().enumerate() {
            let side = usize::from(flux[e] < 0.0);
            let c = mesh.edge_cells[e][side] as usize;
            let offset = grid.edges(c)[mesh.edge_slots[e][side] as usize].mid_offset;
            *out = q[c] + self.limiter[c] * dot(self.gradient[c], offset);
        }
    }
}

/// Adds `w` to the entry of `cell` in a row.
fn put(row: &mut Vec<(u32, f64)>, cell: u32, w: f64) {
    match row.iter_mut().find(|(c, _)| *c == cell) {
        Some((_, v)) => *v += w,
        None => row.push((cell, w)),
    }
}

/// The operator `𝓛 g = ∇·(Mn ∇_t g)` of the implicit step on the unit
/// sphere: the covariant gradient of a cell field, the normal wind of that
/// wind, and the divergence. Each row has at most [`STENCIL_WIDTH`] cells.
/// Divide by `a²` on a planet.
pub fn helmholtz_stencil(grid: &Grid) -> Stencil {
    let mesh = Mesh::new(grid);
    let mut columns = Vec::with_capacity(mesh.cells);
    let mut weights = Vec::with_capacity(mesh.cells);
    let mut row: Vec<(u32, f64)> = Vec::with_capacity(2 * STENCIL_WIDTH);
    // The gradient along an edge `x` with the weight `w`.
    let gradient = |row: &mut Vec<(u32, f64)>, x: usize, w: f64| {
        let [c1, c2] = mesh.edge_cells[x];
        let d = w / mesh.edge_dist[x];
        put(row, c2, d);
        put(row, c1, -d);
    };
    for i in 0..mesh.cells {
        row.clear();
        put(&mut row, i as u32, 0.0);
        for k in 0..4 {
            let e = mesh.cell_edges[i][k] as usize;
            let s0 = mesh.cell_sign[i][k] * mesh.edge_len[e] / mesh.cell_area[i] / mesh.tn[e];
            gradient(&mut row, e, s0);
            for c in mesh.edge_cells[e] {
                let c = c as usize;
                for (j, rec) in mesh.rec_cov[c].iter().enumerate() {
                    let w = -s0 * mesh.ts[e] * 0.5 * dot(*rec, mesh.edge_s[e]);
                    gradient(&mut row, mesh.cell_edges[c][j] as usize, w);
                }
            }
        }
        assert!(row.len() <= STENCIL_WIDTH, "a row has {} cells", row.len());
        let mut c = [i as u32; STENCIL_WIDTH];
        let mut w = [0.0; STENCIL_WIDTH];
        for (k, &(cell, weight)) in row.iter().enumerate() {
            c[k] = cell;
            w[k] = weight;
        }
        columns.push(c);
        weights.push(w);
    }
    Stencil::from_rows(columns, weights)
}
