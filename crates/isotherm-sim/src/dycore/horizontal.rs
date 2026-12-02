//! The horizontal operators of one level of the C-grid, on a sphere of
//! radius `a`. A level has the covariant wind `u` at the edges and a mass
//! `δp` (or a depth) at the cells. The functions take the fields of one
//! level, so a 3D core calls them for each level.

use crate::dycore::Mesh;
use crate::grid::{Grid, Vector, add, dot, scale};
use crate::ops::{STENCIL_WIDTH, Stencil};

/// The vector of each cell from the covariant winds of its edges.
pub fn covariant_to_cells(mesh: &Mesh, u: &[f64], out: &mut [Vector]) {
    for ((out, r), edges) in out.iter_mut().zip(&mesh.rec_cov).zip(&mesh.cell_edges) {
        let f = edges.map(|e| u[e as usize]);
        *out = std::array::from_fn(|c| {
            r[0][c] * f[0] + r[1][c] * f[1] + r[2][c] * f[2] + r[3][c] * f[3]
        });
    }
}

/// The number of corrections in [`covariant_to_cells_corrected`].
pub const CORRECTIONS: usize = 2;

/// The vector of each cell from the covariant winds of its edges, second
/// order on the whole grid. The least-squares vector of
/// [`covariant_to_cells`] is first order in the cells next to the edges of
/// the cube. Each correction moves the wind of each edge to the center of
/// the cell with the gradient of the last vectors, and fits again. `tmp`
/// is a buffer of the size of `out`.
pub fn covariant_to_cells_corrected(
    mesh: &Mesh,
    u: &[f64],
    out: &mut [Vector],
    tmp: &mut [Vector],
) {
    covariant_to_cells(mesh, u, out);
    // Each pass reads the last vectors `from` and writes `to`.
    let (mut from, mut to) = (&mut *out, &mut *tmp);
    for _ in 0..CORRECTIONS {
        for i in 0..from.len() {
            let (r, edges) = (&mesh.rec_cov[i], &mesh.cell_edges[i]);
            let f = edges.map(|e| u[e as usize]);
            let vi = from[i];
            let mut acc: Vector = std::array::from_fn(|c| {
                r[0][c] * f[0] + r[1][c] * f[1] + r[2][c] * f[2] + r[3][c] * f[3]
            });
            for q in 0..4 {
                let n = from[mesh.cell_nbr[i][q] as usize];
                let d = [n[0] - vi[0], n[1] - vi[1], n[2] - vi[2]];
                let a = &mesh.corr_mat[i][q];
                acc[0] -= a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
                acc[1] -= a[3] * d[0] + a[4] * d[1] + a[5] * d[2];
                acc[2] -= a[6] * d[0] + a[7] * d[1] + a[8] * d[2];
            }
            to[i] = acc;
        }
        std::mem::swap(&mut from, &mut to);
    }
    // After the swap, `from` holds the last result.
    if CORRECTIONS % 2 == 1 {
        to.copy_from_slice(from);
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
        let (a, b, s) = (v[c1 as usize], v[c2 as usize], mesh.edge_s[e]);
        let along = (a[0] + b[0]) * s[0] + (a[1] + b[1]) * s[1] + (a[2] + b[2]) * s[2];
        *un = u[e] * mesh.edge_inv_tn[e] - mesh.edge_ts_half[e] * along;
    }
}

/// The normal wind of each edge, as [`normal_wind`], with the vector of each
/// cell moved to the midpoint of the edge with its gradient. The mean of
/// the two cells sits on the geodesic between them, up to a quarter of a
/// cell from the midpoint next to the edges of the cube.
pub fn normal_wind_at_midpoints(mesh: &Mesh, u: &[f64], v: &[Vector], un: &mut [f64]) {
    for (e, un) in un.iter_mut().enumerate() {
        let s = mesh.edge_s[e];
        let (cells, w) = (&mesh.mid_cells[e], &mesh.mid_w[e]);
        let mut along = 0.0;
        for j in 0..10 {
            let x = &v[cells[j] as usize];
            along += w[j] * (x[0] * s[0] + x[1] * s[1] + x[2] * s[2]);
        }
        *un = (u[e] - mesh.ts[e] * along) * mesh.edge_inv_tn[e];
    }
}

/// [`normal_wind_at_midpoints`] and the moved wind of
/// [`vorticity_on_geodesics`] in one pass: the vector of each cell is read
/// once for both.
pub fn edge_winds(mesh: &Mesh, u: &[f64], v: &[Vector], un: &mut [f64], moved: &mut [f64]) {
    for (e, (un, moved)) in un.iter_mut().zip(moved.iter_mut()).enumerate() {
        let (s, t) = (mesh.edge_s[e], mesh.edge_t[e]);
        let (cells, wm, wg) = (&mesh.mid_cells[e], &mesh.mid_w[e], &mesh.geo_w[e]);
        let (mut along, mut shift) = (0.0, 0.0);
        for j in 0..10 {
            let x = &v[cells[j] as usize];
            along += wm[j] * (x[0] * s[0] + x[1] * s[1] + x[2] * s[2]);
            shift += wg[j] * (x[0] * t[0] + x[1] * t[1] + x[2] * t[2]);
        }
        *un = (u[e] - mesh.ts[e] * along) * mesh.edge_inv_tn[e];
        *moved = u[e] + shift;
    }
}

/// The mean of the two cells of each edge.
pub fn cells_to_edges(mesh: &Mesh, c: &[f64], out: &mut [f64]) {
    for (e, out) in out.iter_mut().enumerate() {
        let [c1, c2] = mesh.edge_cells[e];
        *out = 0.5 * (c[c1 as usize] + c[c2 as usize]);
    }
}

/// The value of a cell field at the midpoint of each edge: the mean of the
/// two cells, each moved to the midpoint with its gradient. The plain mean
/// of [`cells_to_edges`] sits on the geodesic between the cells, up to a
/// quarter of a cell from the midpoint next to the edges of the cube.
pub fn cells_to_midpoints(mesh: &Mesh, c: &[f64], out: &mut [f64]) {
    for ((out, cells), w) in out.iter_mut().zip(&mesh.mid_cells).zip(&mesh.mid_w) {
        let mut sum = 0.0;
        for j in 0..10 {
            sum += w[j] * c[cells[j] as usize];
        }
        *out = sum;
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
    let inv_a = 1.0 / a;
    for ((out, edges), w) in out.iter_mut().zip(&mesh.cell_edges).zip(&mesh.div_w) {
        let sum = w[0] * flux[edges[0] as usize]
            + w[1] * flux[edges[1] as usize]
            + w[2] * flux[edges[2] as usize]
            + w[3] * flux[edges[3] as usize];
        *out = sum * inv_a;
    }
}

/// The relative vorticity at each vertex, from the circulation of the
/// covariant wind around the polygon of the cell centers.
pub fn vorticity(mesh: &Mesh, a: f64, u: &[f64], out: &mut [f64]) {
    let inv_a = 1.0 / a;
    for ((out, edges), w) in out.iter_mut().zip(&mesh.vert_edges).zip(&mesh.vert_circ) {
        let sum = w[0] * u[edges[0] as usize]
            + w[1] * u[edges[1] as usize]
            + w[2] * u[edges[2] as usize]
            + w[3] * u[edges[3] as usize];
        *out = sum * inv_a;
    }
}

/// The relative vorticity at each vertex, with the wind of each edge moved
/// to the geodesic between the cell centers with the vectors `v` of the
/// cells. At a corner of the cube, the midpoints of the three edges are a
/// quarter of a cell off the geodesics, all in the same sense, and the
/// circulation of [`vorticity`] is wrong by most of the vorticity.
pub fn vorticity_on_geodesics(
    mesh: &Mesh,
    a: f64,
    u: &[f64],
    v: &[Vector],
    moved: &mut [f64],
    out: &mut [f64],
) {
    for (e, m) in moved.iter_mut().enumerate() {
        let t = mesh.edge_t[e];
        let (cells, w) = (&mesh.mid_cells[e], &mesh.geo_w[e]);
        let mut shift = 0.0;
        for j in 0..10 {
            let x = &v[cells[j] as usize];
            shift += w[j] * (x[0] * t[0] + x[1] * t[1] + x[2] * t[2]);
        }
        *m = u[e] + shift;
    }
    vorticity(mesh, a, moved, out);
}

/// The covariant gradient of a cell field along each edge:
/// `(φ_c2 − φ_c1) / (d a)`.
pub fn gradient(mesh: &Mesh, a: f64, phi: &[f64], out: &mut [f64]) {
    let inv_a = 1.0 / a;
    for ((out, cells), inv) in out
        .iter_mut()
        .zip(&mesh.edge_cells)
        .zip(&mesh.edge_inv_dist)
    {
        *out = (phi[cells[1] as usize] - phi[cells[0] as usize]) * (inv * inv_a);
    }
}

/// The Coriolis and vorticity term of each edge: the potential vorticity
/// times the tangential mass flux, `Σ w (q̄_e + q̄_e′)/2 F_e′` over the
/// edges `e′` of [`Mesh::cor_edges`], with `q̄` the mean of the two vertices
/// of an edge. The weights are antisymmetric and the potential vorticity is
/// symmetric in `e` and `e′`, so the term does no work (Ringler et al.
/// 2010). `q` is at the vertices, and `flux` is the normal mass flux.
pub fn vorticity_term(mesh: &Mesh, q: &[f64], flux: &[f64], out: &mut [f64]) {
    for (e, out) in out.iter_mut().enumerate() {
        let [v1, v2] = mesh.edge_verts[e];
        let qe = 0.5 * (q[v1 as usize] + q[v2 as usize]);
        let mut sum = 0.0;
        for (&e2, &w) in mesh.cor_edges[e].iter().zip(&mesh.cor_w[e]) {
            let [u1, u2] = mesh.edge_verts[e2 as usize];
            let q2 = 0.5 * (q[u1 as usize] + q[u2 as usize]);
            sum += w * 0.5 * (qe + q2) * flux[e2 as usize];
        }
        *out = sum;
    }
}

/// The diagnostics of one level.
pub struct Work {
    /// The vector of each cell.
    pub v: Vec<Vector>,
    /// A buffer of the size of `v`.
    pub v_tmp: Vec<Vector>,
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
    /// The temperature at the edges, for the 3D core.
    pub t_edge: Vec<f64>,
    /// The wind of the edges moved to the geodesics, for the vorticity.
    pub u_moved: Vec<f64>,
}

impl Work {
    pub fn new(mesh: &Mesh) -> Work {
        Work {
            v: vec![[0.0; 3]; mesh.cells],
            v_tmp: vec![[0.0; 3]; mesh.cells],
            un: vec![0.0; mesh.edges],
            flux: vec![0.0; mesh.edges],
            flux_cell: vec![[0.0; 3]; mesh.cells],
            zeta: vec![0.0; mesh.vertices],
            mass_vert: vec![0.0; mesh.vertices],
            q: vec![0.0; mesh.vertices],
            kinetic: vec![0.0; mesh.cells],
            mass_edge: vec![0.0; mesh.edges],
            t_edge: vec![0.0; mesh.edges],
            u_moved: vec![0.0; mesh.edges],
        }
    }

    /// The diagnostics of the wind `u` and the mass at the cells. `f` is the
    /// Coriolis parameter at the vertices.
    pub fn diagnose(&mut self, mesh: &Mesh, a: f64, f: &[f64], mass: &[f64], u: &[f64]) {
        covariant_to_cells_corrected(mesh, u, &mut self.v, &mut self.v_tmp);
        edge_winds(mesh, u, &self.v, &mut self.un, &mut self.u_moved);
        cells_to_midpoints(mesh, mass, &mut self.mass_edge);
        for ((fl, m), un) in self.flux.iter_mut().zip(&self.mass_edge).zip(&self.un) {
            *fl = m * un;
        }
        vorticity(mesh, a, &self.u_moved, &mut self.zeta);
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
