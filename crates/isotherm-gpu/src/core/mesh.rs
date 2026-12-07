//! The tables of the mesh of the core, packed for the shaders. Each table is
//! a list of 32-bit words, in the layout of the structs of `core_common.wgsl`:
//! every member is a `vec4`, so a row has no padding.

#![allow(clippy::needless_range_loop)]

use isotherm_sim::dycore::Mesh;
use isotherm_sim::dycore::cases::{coriolis, lat_lon};
use isotherm_sim::dycore::step::rot_weights;
use isotherm_sim::dycore::tracer::quadratic_tables;
use isotherm_sim::grid::Grid;

/// The packed tables of a mesh.
pub struct Tables {
    /// `CellA`: 6 vec4: the edges, the neighbors, `div_w`, `lap_w`,
    /// `(1/area, area, latitude, ground geopotential)`, and `sign·length`.
    pub cell_a: Vec<u32>,
    /// `CellB`: 8 vec4: `rec_cov` and `rec_nrm` of the 4 edges.
    pub cell_b: Vec<u32>,
    /// `CellC`: 12 vec4: the rows of the matrices `corr_mat`, 3 for each neighbor.
    pub cell_c: Vec<u32>,
    /// `QuadT`: 10 vec4: the 8 cells, and the weights of the 4 edges.
    pub quad: Vec<u32>,
    /// `EdgeT`: 7 vec4.
    pub edge_t: Vec<u32>,
    /// `EdgeM`: 13 vec4: the 12 slots of the cells (10 used), `mid_w`, `geo_w`,
    /// and the 8 slots (6 used) of `cor_edges` and `cor_w`.
    pub edge_m: Vec<u32>,
    /// `VertT`: 5 vec4.
    pub vert_t: Vec<u32>,
}

pub const CELL_A: usize = 6 * 16;
pub const CELL_B: usize = 8 * 16;
pub const CELL_C: usize = 12 * 16;
pub const QUAD: usize = 10 * 16;
pub const EDGE_T: usize = 7 * 16;
pub const EDGE_M: usize = 9 * 16;
pub const VERT_T: usize = 5 * 16;

fn f(x: f64) -> u32 {
    (x as f32).to_bits()
}

/// Packs the tables of `mesh` on `grid`, with the Coriolis parameter of the
/// planet and the geopotential of its ground.
pub fn tables(grid: &Grid, mesh: &Mesh, omega: f64, axis: [f64; 3], phis: &[f64]) -> Tables {
    let n = mesh.cells;
    let mut cell_a = Vec::with_capacity(n * 24);
    let mut cell_b = Vec::with_capacity(n * 32);
    let mut cell_c = Vec::with_capacity(n * 48);
    for i in 0..n {
        cell_a.extend_from_slice(&mesh.cell_edges[i]);
        cell_a.extend_from_slice(&mesh.cell_nbr[i]);
        cell_a.extend(mesh.div_w[i].map(f));
        cell_a.extend(mesh.lap_w[i].map(f));
        cell_a.extend([
            f(mesh.cell_inv_area[i]),
            f(mesh.cell_area[i]),
            f(lat_lon(mesh.cell_center[i]).0),
            f(phis[i]),
        ]);
        for k in 0..4 {
            let e = mesh.cell_edges[i][k] as usize;
            cell_a.push(f(mesh.cell_sign[i][k] * mesh.edge_len[e]));
        }
        for k in 0..4 {
            cell_b.extend(mesh.rec_cov[i][k].map(f));
            cell_b.push(0);
        }
        for k in 0..4 {
            cell_b.extend(mesh.rec_nrm[i][k].map(f));
            cell_b.push(0);
        }
        for q in 0..4 {
            let a = &mesh.corr_mat[i][q];
            for r in 0..3 {
                cell_c.extend([f(a[3 * r]), f(a[3 * r + 1]), f(a[3 * r + 2]), 0]);
            }
        }
    }
    let (qc, qw) = quadratic_tables(grid, mesh);
    let mut quad = Vec::with_capacity(n * 40);
    for i in 0..n {
        quad.extend_from_slice(&qc[i]);
        for s in 0..4 {
            quad.extend(qw[i][s].map(f));
        }
    }
    let ne = mesh.edges;
    let rot = rot_weights(mesh);
    let mut edge_t = Vec::with_capacity(ne * 28);
    let mut edge_m = Vec::with_capacity(ne * 52);
    for e in 0..ne {
        edge_t.extend([
            mesh.edge_cells[e][0],
            mesh.edge_cells[e][1],
            mesh.edge_verts[e][0],
            mesh.edge_verts[e][1],
        ]);
        edge_t.extend([
            f(mesh.edge_inv_dist[e]),
            f(mesh.edge_inv_tn[e]),
            f(mesh.ts[e]),
            f(mesh.edge_ts_half[e]),
        ]);
        edge_t.extend([f(mesh.edge_len[e]), f(mesh.edge_dist[e]), f(rot[e]), 0]);
        for v in [mesh.edge_s[e], mesh.edge_t[e], mesh.edge_mxt[e]] {
            edge_t.extend([f(v[0]), f(v[1]), f(v[2]), 0]);
        }
        edge_t.extend([
            u32::from(mesh.edge_slots[e][0]),
            u32::from(mesh.edge_slots[e][1]),
            0,
            0,
        ]);
        for j in 0..12 {
            edge_m.push(if j < 10 { mesh.mid_cells[e][j] } else { 0 });
        }
        for j in 0..12 {
            edge_m.push(if j < 10 { f(mesh.mid_w[e][j]) } else { 0 });
        }
        for j in 0..12 {
            edge_m.push(if j < 10 { f(mesh.geo_w[e][j]) } else { 0 });
        }
        for j in 0..8 {
            edge_m.push(if j < 6 {
                mesh.cor_edges[e][j]
            } else {
                e as u32
            });
        }
        for j in 0..8 {
            edge_m.push(if j < 6 { f(mesh.cor_w[e][j]) } else { 0 });
        }
    }
    let cor = coriolis(mesh, omega, axis);
    let mut vert_t = Vec::with_capacity(mesh.vertices * 20);
    for v in 0..mesh.vertices {
        vert_t.extend_from_slice(&mesh.vert_edges[v]);
        vert_t.extend_from_slice(&mesh.vert_cells[v]);
        vert_t.extend(mesh.vert_circ[v].map(f));
        vert_t.extend(mesh.vert_weight[v].map(f));
        vert_t.extend([f(cor[v]), 0, 0, 0]);
    }
    Tables {
        cell_a,
        cell_b,
        cell_c,
        quad,
        edge_t,
        edge_m,
        vert_t,
    }
}
