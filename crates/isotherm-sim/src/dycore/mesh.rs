//! The edges and the vertices of the grid, with the geometry of the C-grid.
//! All lengths and areas are on the unit sphere. Multiply a length by the
//! radius of the planet, and an area by its square.
//!
//! The wind of an edge `e` is the covariant component along the geodesic
//! `t` between the two cell centers. The edge goes from the cell `c1` to the
//! cell `c2`, with `c1 < c2`. The unit normal `n` points from `c1` to `c2`,
//! and `s = m × n` runs along the edge, with `m` the midpoint.

use std::collections::HashMap;
use std::f64::consts::FRAC_PI_4;

use crate::grid::{Grid, Vector, add, cross, dot, face_dir, normalize, scale, sub};

/// The most edges and cells at a vertex. A vertex at a corner of the cube
/// has 3, and its fourth entry has the weight 0.
pub const VERTEX_WIDTH: usize = 4;

/// The geometry of the C-grid.
#[derive(Clone, Debug)]
pub struct Mesh {
    /// The cells of the mesh. The cell `i` is the cell `i` of the grid.
    pub cells: usize,
    pub cell_center: Vec<Vector>,
    pub cell_area: Vec<f64>,
    /// The four edges of a cell, in the order of [`Grid::edges`].
    pub cell_edges: Vec<[u32; 4]>,
    /// `+1` if the cell is the cell `c1` of the edge, else `-1`.
    pub cell_sign: Vec<[f64; 4]>,
    /// The unit vectors `e1` and `e2` of the tangent plane of a cell.
    pub basis: Vec<[Vector; 2]>,
    /// The least-squares matrix `(MᵀM)⁻¹Mᵀ` of a cell, with the rows of `M`
    /// the unit tangents `t` of its edges in the basis. It takes the
    /// covariant components of the edges to the vector of the cell.
    pub p_cov: Vec<[[f64; 4]; 2]>,
    /// The same matrix for the components along the normals `n`.
    pub p_nrm: Vec<[[f64; 4]; 2]>,
    /// The vector of a cell for the unit component of each of its edges:
    /// `p[0][k] e1 + p[1][k] e2`.
    pub rec_cov: Vec<[Vector; 4]>,
    pub rec_nrm: Vec<[Vector; 4]>,
    /// The weight of the flux of each edge of a cell in its divergence on
    /// the unit sphere: `sign · length / area`.
    pub div_w: Vec<[f64; 4]>,
    /// The cells next to a cell, in the order of its edges, with the weight
    /// `length / distance` of each edge in the Laplacian on the unit sphere,
    /// and `1 / area`.
    pub cell_nbr: Vec<[u32; 4]>,
    pub lap_w: Vec<[f64; 4]>,
    pub cell_inv_area: Vec<f64>,
    /// The weights of the correction of the cell vector: the change of the
    /// wind from the center of the cell to the midpoint of its edge `k` is
    /// `Σ_q corr[k][q] (V_q − V_c)`, with `q` the neighbors. It makes the
    /// vector of a cell second order next to the edges of the cube, where
    /// the tangents of the edges bend.
    pub corr: Vec<[[f64; 4]; 4]>,
    /// The matrix `Σ_k corr[k][q] rec_cov[k] ⊗ t_k` of each neighbor `q` of a
    /// cell, row major: one step of [`crate::dycore::horizontal::covariant_to_cells_corrected`]
    /// is `V − Σ_q A_q (V_q − V_c)`.
    pub corr_mat: Vec<[[f64; 9]; 4]>,
    /// The weights that move the covariant wind of an edge from the
    /// midpoint of the edge to the point where the geodesic between the
    /// two cell centers crosses it: `Σ_side ½ Σ_q shift[side][q] (V_q − V_c)`
    /// along `t`, with `c` the cell of the side and `q` its neighbors.
    pub shift: Vec<[[f64; 4]; 2]>,
    /// The cells of the two sides of an edge and their neighbors, as
    /// `[c1, its 4 neighbors, c2, its 4 neighbors]`, with the weights that
    /// give a field at the midpoint of the edge, and the weights of the shift
    /// of the wind to the geodesic.
    pub mid_cells: Vec<[u32; 10]>,
    pub mid_w: Vec<[f64; 10]>,
    pub geo_w: Vec<[f64; 10]>,

    pub edges: usize,
    pub edge_cells: Vec<[u32; 2]>,
    /// The index of the edge in the edges of `c1` and of `c2`.
    pub edge_slots: Vec<[u8; 2]>,
    pub edge_verts: Vec<[u32; 2]>,
    pub edge_mid: Vec<Vector>,
    /// The length of the edge.
    pub edge_len: Vec<f64>,
    /// The distance between the two cell centers.
    pub edge_dist: Vec<f64>,
    /// `1 / edge_dist`.
    pub edge_inv_dist: Vec<f64>,
    /// `1 / tn`, and `ts / (2 tn)`.
    pub edge_inv_tn: Vec<f64>,
    pub edge_ts_half: Vec<f64>,
    pub edge_n: Vec<Vector>,
    pub edge_s: Vec<Vector>,
    pub edge_t: Vec<Vector>,
    /// `m × t` of each edge.
    pub edge_mxt: Vec<Vector>,
    /// `t · n` and `t · s`.
    pub tn: Vec<f64>,
    pub ts: Vec<f64>,

    pub vertices: usize,
    pub vert_pos: Vec<Vector>,
    /// The area of the polygon of the cell centers around the vertex.
    pub vert_area: Vec<f64>,
    pub vert_edges: Vec<[u32; VERTEX_WIDTH]>,
    /// The sign of the circulation of the edge around the vertex, or 0 for
    /// an entry that is not used.
    pub vert_sign: Vec<[f64; VERTEX_WIDTH]>,
    pub vert_cells: Vec<[u32; VERTEX_WIDTH]>,
    /// The share of the dual area of the vertex in each cell, which adds up
    /// to 1.
    pub vert_weight: Vec<[f64; VERTEX_WIDTH]>,
    /// The weight of the wind of each edge of a vertex in its vorticity on
    /// the unit sphere: `sign · distance / area`.
    pub vert_circ: Vec<[f64; VERTEX_WIDTH]>,
    /// The six other edges of the two cells of each edge, and the weight of
    /// the flux of each in the tangential flux of the edge. The weights are
    /// antisymmetric in the inner product `Σ length · distance` and exact
    /// for a uniform flux, as in Thuburn et al. (2009) and Ringler et al.
    /// (2010). They start from the antisymmetric part of those of the mean
    /// of the two cell vectors of
    /// [`normal_to_cells`](crate::dycore::horizontal::normal_to_cells), and
    /// a least squares makes their first moment small.
    pub cor_edges: Vec<[u32; 6]>,
    pub cor_w: Vec<[f64; 6]>,
}

/// The area of the spherical triangle of three unit vectors.
pub fn triangle_area(a: Vector, b: Vector, c: Vector) -> f64 {
    let num = dot(a, cross(b, c)).abs();
    let den = 1.0 + dot(a, b) + dot(b, c) + dot(c, a);
    2.0 * num.atan2(den)
}

impl Mesh {
    pub fn new(grid: &Grid) -> Mesh {
        let n = grid.n();
        let cells = grid.len();
        let bound: Vec<f64> = (0..=n)
            .map(|i| ((i as f64 / n as f64 * 2.0 - 1.0) * FRAC_PI_4).tan())
            .collect();

        // The vertices, and the two vertices of each edge of each cell.
        let mut keys: HashMap<[i64; 3], u32> = HashMap::new();
        let mut vert_pos: Vec<Vector> = Vec::new();
        let mut vertex = |p: Vector| -> u32 {
            let key = p.map(|x| (x * 1e9).round() as i64);
            *keys.entry(key).or_insert_with(|| {
                vert_pos.push(p);
                (vert_pos.len() - 1) as u32
            })
        };
        let mut cell_ends = Vec::with_capacity(cells);
        for i in 0..cells {
            let (face, x, y) = grid.face_xy(i);
            let mut v = |a: usize, b: usize| vertex(face_dir(face, bound[a], bound[b]));
            cell_ends.push([
                [v(x, y), v(x, y + 1)],
                [v(x + 1, y), v(x + 1, y + 1)],
                [v(x, y), v(x + 1, y)],
                [v(x, y + 1), v(x + 1, y + 1)],
            ]);
        }

        let mut mesh = Mesh {
            cells,
            cell_center: (0..cells).map(|i| grid.center(i)).collect(),
            cell_area: grid.areas().to_vec(),
            cell_edges: vec![[0; 4]; cells],
            cell_sign: vec![[0.0; 4]; cells],
            basis: Vec::with_capacity(cells),
            p_cov: Vec::with_capacity(cells),
            p_nrm: Vec::with_capacity(cells),
            rec_cov: Vec::with_capacity(cells),
            rec_nrm: Vec::with_capacity(cells),
            div_w: Vec::new(),
            cell_nbr: Vec::new(),
            lap_w: Vec::new(),
            cell_inv_area: Vec::new(),
            corr: Vec::with_capacity(cells),
            corr_mat: Vec::new(),
            shift: Vec::new(),
            mid_cells: Vec::new(),
            mid_w: Vec::new(),
            geo_w: Vec::new(),
            edges: 0,
            edge_cells: Vec::new(),
            edge_slots: Vec::new(),
            edge_verts: Vec::new(),
            edge_mid: Vec::new(),
            edge_len: Vec::new(),
            edge_dist: Vec::new(),
            edge_inv_dist: Vec::new(),
            edge_inv_tn: Vec::new(),
            edge_ts_half: Vec::new(),
            edge_n: Vec::new(),
            edge_s: Vec::new(),
            edge_t: Vec::new(),
            edge_mxt: Vec::new(),
            tn: Vec::new(),
            ts: Vec::new(),
            vertices: vert_pos.len(),
            vert_pos,
            vert_area: Vec::new(),
            vert_edges: Vec::new(),
            vert_sign: Vec::new(),
            vert_cells: Vec::new(),
            vert_weight: Vec::new(),
            vert_circ: Vec::new(),
            cor_edges: Vec::new(),
            cor_w: Vec::new(),
        };

        // The edges, each from the cell with the lower index.
        for i in 0..cells {
            for (k, edge) in grid.edges(i).iter().enumerate() {
                let j = edge.neighbor as usize;
                if j < i {
                    continue;
                }
                let id = mesh.edge_cells.len() as u32;
                let ends = cell_ends[i][k];
                let m = normalize(add(
                    mesh.vert_pos[ends[0] as usize],
                    mesh.vert_pos[ends[1] as usize],
                ));
                mesh.edge_cells.push([i as u32, j as u32]);
                mesh.edge_slots.push([k as u8, edge.back]);
                mesh.edge_verts.push(ends);
                mesh.edge_mid.push(m);
                mesh.edge_len.push(edge.length);
                mesh.edge_dist.push(edge.distance);
                mesh.edge_inv_dist.push(1.0 / edge.distance);
                mesh.edge_n.push(edge.normal);
                mesh.edge_s.push(cross(m, edge.normal));
                mesh.edge_t.push(edge.tangent);
                mesh.edge_mxt.push(cross(m, edge.tangent));
                mesh.tn.push(dot(edge.tangent, edge.normal));
                mesh.ts.push(dot(edge.tangent, cross(m, edge.normal)));
                mesh.cell_edges[i][k] = id;
                mesh.cell_sign[i][k] = 1.0;
                mesh.cell_edges[j][edge.back as usize] = id;
                mesh.cell_sign[j][edge.back as usize] = -1.0;
            }
        }
        mesh.edges = mesh.edge_cells.len();

        mesh.div_w = (0..cells)
            .map(|i| {
                std::array::from_fn(|k| {
                    let e = mesh.cell_edges[i][k] as usize;
                    mesh.cell_sign[i][k] * mesh.edge_len[e] / mesh.cell_area[i]
                })
            })
            .collect();
        mesh.cell_nbr = (0..cells)
            .map(|i| {
                std::array::from_fn(|k| {
                    let [c1, c2] = mesh.edge_cells[mesh.cell_edges[i][k] as usize];
                    if c1 as usize == i { c2 } else { c1 }
                })
            })
            .collect();
        mesh.lap_w = (0..cells)
            .map(|i| {
                std::array::from_fn(|k| {
                    let e = mesh.cell_edges[i][k] as usize;
                    mesh.edge_len[e] / mesh.edge_dist[e]
                })
            })
            .collect();
        mesh.cell_inv_area = mesh.cell_area.iter().map(|a| 1.0 / a).collect();
        mesh.edge_inv_tn = mesh.tn.iter().map(|t| 1.0 / t).collect();
        mesh.edge_ts_half = mesh
            .ts
            .iter()
            .zip(&mesh.tn)
            .map(|(s, t)| 0.5 * s / t)
            .collect();
        mesh.build_vertices();
        mesh.vert_circ = (0..mesh.vertices)
            .map(|v| {
                std::array::from_fn(|k| {
                    let e = mesh.vert_edges[v][k] as usize;
                    mesh.vert_sign[v][k] * mesh.edge_dist[e] / mesh.vert_area[v]
                })
            })
            .collect();
        mesh.build_reconstruction();
        for i in 0..cells {
            let c = mesh.cell_center[i];
            let w = grid.lsq(i);
            let corr = std::array::from_fn(|k| {
                let m = mesh.edge_mid[mesh.cell_edges[i][k] as usize];
                let d = sub(scale(m, 1.0 / dot(m, c)), c);
                std::array::from_fn(|q| dot(w[q], d))
            });
            mesh.corr.push(corr);
        }
        mesh.corr_mat = (0..cells)
            .map(|i| {
                std::array::from_fn(|q| {
                    let mut a = [0.0; 9];
                    for k in 0..4 {
                        let e = mesh.cell_edges[i][k] as usize;
                        let (r, t) = (mesh.rec_cov[i][k], mesh.edge_t[e]);
                        for x in 0..3 {
                            for y in 0..3 {
                                a[3 * x + y] += mesh.corr[i][k][q] * r[x] * t[y];
                            }
                        }
                    }
                    a
                })
            })
            .collect();
        for e in 0..mesh.edges {
            let [c1, c2] = mesh.edge_cells[e];
            let (a, b) = (mesh.cell_center[c1 as usize], mesh.cell_center[c2 as usize]);
            let [v1, v2] = mesh.edge_verts[e];
            let (p, q) = (mesh.vert_pos[v1 as usize], mesh.vert_pos[v2 as usize]);
            let m = mesh.edge_mid[e];
            let mut x = normalize(cross(cross(a, b), cross(p, q)));
            if dot(x, m) < 0.0 {
                x = scale(x, -1.0);
            }
            let sh = [c1, c2].map(|c| {
                let c = c as usize;
                let cc = mesh.cell_center[c];
                let d = sub(
                    sub(scale(x, 1.0 / dot(x, cc)), cc),
                    sub(scale(m, 1.0 / dot(m, cc)), cc),
                );
                let w = grid.lsq(c);
                std::array::from_fn(|k| 0.5 * dot(w[k], d))
            });
            mesh.shift.push(sh);
        }
        for e in 0..mesh.edges {
            let (mut cells, mut mid, mut geo) = ([0u32; 10], [0.0; 10], [0.0; 10]);
            for side in 0..2 {
                let c = mesh.edge_cells[e][side] as usize;
                let w = mesh.corr[c][mesh.edge_slots[e][side] as usize];
                let sh = mesh.shift[e][side];
                cells[5 * side] = c as u32;
                mid[5 * side] = 0.5 * (1.0 - w.iter().sum::<f64>());
                geo[5 * side] = -sh.iter().sum::<f64>();
                for q in 0..4 {
                    cells[5 * side + 1 + q] = mesh.cell_nbr[c][q];
                    mid[5 * side + 1 + q] = 0.5 * w[q];
                    geo[5 * side + 1 + q] = sh[q];
                }
            }
            mesh.mid_cells.push(cells);
            mesh.mid_w.push(mid);
            mesh.geo_w.push(geo);
        }
        mesh.build_coriolis();
        mesh
    }

    /// The weights of [`Mesh::cor_edges`]. `M(e, e′)` is the weight of the
    /// flux of `e′` in the mean of the two cell vectors of `e`, along
    /// `m × t`, times `l d` of `e`. The weights are antisymmetric, so the
    /// term does no work, and exact for a uniform flux, as `M` is. Within
    /// these two conditions, they make the first moment of
    /// [`Mesh::coriolis_moment`] small by least squares, and they stay near
    /// the antisymmetric part of `M`. The weight is the sum over `l d`.
    fn build_coriolis(&mut self) {
        let ne = self.edges;
        let others = |e: usize| -> [usize; 6] {
            let mut out = [e; 6];
            let mut j = 0;
            for c in self.edge_cells[e] {
                for &e2 in &self.cell_edges[c as usize] {
                    if e2 as usize != e {
                        out[j] = e2 as usize;
                        j += 1;
                    }
                }
            }
            assert_eq!(j, 6, "the edge {e} has {j} other edges in its cells");
            out
        };
        let raw = |e: usize, e2: usize| -> f64 {
            let mut w = 0.0;
            for c in self.edge_cells[e] {
                let c = c as usize;
                for k in 0..4 {
                    if self.cell_edges[c][k] as usize == e2 {
                        w += 0.5 * dot(self.rec_nrm[c][k], self.edge_mxt[e]);
                    }
                }
            }
            w * self.edge_len[e] * self.edge_dist[e]
        };
        let nbr: Vec<[usize; 6]> = (0..ne).map(others).collect();
        let ld: Vec<f64> = (0..ne)
            .map(|e| self.edge_len[e] * self.edge_dist[e])
            .collect();

        // One unknown `u` for each pair of edges: `M(e, e′) = L u` and
        // `M(e′, e) = −L u`, with `L` the geometric mean of `l d`. The weight
        // of `e′` in `e` is `coef · u`. It starts as the antisymmetric part.
        let mut slot = vec![[0usize; 6]; ne];
        let mut coef = vec![[0.0; 6]; ne];
        let mut u0 = Vec::with_capacity(3 * ne);
        for e in 0..ne {
            for (j, &e2) in nbr[e].iter().enumerate() {
                if e2 < e {
                    continue;
                }
                let k = nbr[e2].iter().position(|&o| o == e).expect("a pair");
                let l = (ld[e] * ld[e2]).sqrt();
                let p = u0.len();
                u0.push(0.5 * (raw(e, e2) - raw(e2, e)) / l);
                (slot[e][j], coef[e][j]) = (p, l / ld[e]);
                (slot[e2][k], coef[e2][k]) = (p, -l / ld[e2]);
            }
        }
        let np = u0.len();
        let weights = |u: &[f64]| -> Vec<[f64; 6]> {
            (0..ne)
                .map(|e| std::array::from_fn(|j| coef[e][j] * u[slot[e][j]]))
                .collect()
        };
        let gather = |g: &[[f64; 6]]| -> Vec<f64> {
            let mut out = vec![0.0; np];
            for e in 0..ne {
                for j in 0..6 {
                    out[slot[e][j]] += coef[e][j] * g[e][j];
                }
            }
            out
        };

        // The exactness for the uniform fluxes along `n` and `s` of each
        // edge, with the target of `M`, and the first moments.
        let mut exact = vec![[[0.0; 6]; 2]; ne];
        let mut target = vec![0.0; 2 * ne];
        let mut moment = vec![[[0.0; 6]; 4]; ne];
        for e in 0..ne {
            let basis = [self.edge_n[e], self.edge_s[e]];
            for (j, &e2) in nbr[e].iter().enumerate() {
                let w = raw(e, e2) / ld[e];
                for (r, b) in basis.iter().enumerate() {
                    exact[e][r][j] = dot(*b, self.edge_n[e2]);
                    target[2 * e + r] += w * exact[e][r][j];
                }
                let m = self.moment_row(e, e2);
                for q in 0..4 {
                    moment[e][q][j] = m[q];
                }
            }
            for (r, b) in basis.iter().enumerate() {
                target[2 * e + r] += raw(e, e) / ld[e] * dot(*b, self.edge_n[e]);
            }
        }
        let c = |u: &[f64]| apply_rows(&exact, &weights(u));
        let ct = |lam: &[f64]| gather(&rows_t(&exact, lam));
        let tnorm = target.iter().map(|x| x * x).sum::<f64>().sqrt();
        // The smallest change `Cᵀ λ` that makes `u` exact.
        let project = |u: &mut Vec<f64>| {
            let rhs: Vec<f64> = c(u).iter().zip(&target).map(|(a, b)| b - a).collect();
            let mut lam = vec![0.0; 2 * ne];
            conjugate_gradients(|x| c(&ct(x)), &rhs, &mut lam, 1e-13 * tnorm, 10 * ne);
            for (u, d) in u.iter_mut().zip(ct(&lam)) {
                *u += d;
            }
            let res = c(u)
                .iter()
                .zip(&target)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>();
            assert!(
                res.sqrt() <= 1e-10 * tnorm,
                "the weights of the vorticity term are not exact for a uniform flux: \
                 residual {:.2e} of {tnorm:.2e}",
                res.sqrt()
            );
        };
        let mut start = u0;
        project(&mut start);
        // The least squares of the moment, with a penalty on the exactness
        // and a pull toward the start, then the exact projection.
        let (mu, eps) = (CORIOLIS_PENALTY, CORIOLIS_PULL);
        let ctt = ct(&target);
        let b: Vec<f64> = (0..np).map(|p| mu * ctt[p] + eps * start[p]).collect();
        let normal = |u: &[f64]| -> Vec<f64> {
            let w = weights(u);
            let a = gather(&rows_t(&moment, &apply_rows(&moment, &w)));
            let cc = ct(&apply_rows(&exact, &w));
            (0..np).map(|p| a[p] + mu * cc[p] + eps * u[p]).collect()
        };
        let mut u = start.clone();
        let bnorm = b.iter().map(|x| x * x).sum::<f64>().sqrt();
        let goal = CORIOLIS_TOLERANCE * bnorm;
        conjugate_gradients(normal, &b, &mut u, goal, CORIOLIS_ITERATIONS);
        project(&mut u);
        let w = weights(&u);
        for e in 0..ne {
            self.cor_edges.push(nbr[e].map(|o| o as u32));
            self.cor_w.push(w[e]);
        }
    }

    /// The first moment of the weight of `e2` in the tangential flux of
    /// `e`, over the distance of `e`: `(b · n′) (g · (m′ − m)) / 2d` for
    /// `b` and `g` each `n` and `s` of `e`, in the order `bg` = `nn`, `ns`,
    /// `sn`, `ss`. With the mean of the potential vorticity of two edges,
    /// the sum of the weights times these rows is the error of the term for
    /// a uniform flux and a uniform gradient of the potential vorticity.
    fn moment_row(&self, e: usize, e2: usize) -> [f64; 4] {
        let basis = [self.edge_n[e], self.edge_s[e]];
        let dm = sub(self.edge_mid[e2], self.edge_mid[e]);
        let scale = 0.5 / self.edge_dist[e];
        std::array::from_fn(|q| dot(basis[q / 2], self.edge_n[e2]) * dot(basis[q % 2], dm) * scale)
    }

    /// The size of the first moment of the weights of each edge: the
    /// Frobenius norm of the four sums of [`Mesh::moment_row`].
    pub fn coriolis_moment(&self) -> Vec<f64> {
        (0..self.edges)
            .map(|e| {
                let mut m = [0.0; 4];
                for (&e2, &w) in self.cor_edges[e].iter().zip(&self.cor_w[e]) {
                    let r = self.moment_row(e, e2 as usize);
                    for q in 0..4 {
                        m[q] += w * r[q];
                    }
                }
                m.iter().map(|x| x * x).sum::<f64>().sqrt()
            })
            .collect()
    }

    fn build_vertices(&mut self) {
        let nv = self.vertices;
        let mut edges_of: Vec<Vec<u32>> = vec![Vec::new(); nv];
        for (e, ends) in self.edge_verts.iter().enumerate() {
            for &v in ends {
                edges_of[v as usize].push(e as u32);
            }
        }
        for v in 0..nv {
            let p = self.vert_pos[v];
            let mut es = [0u32; VERTEX_WIDTH];
            let mut sign = [0.0; VERTEX_WIDTH];
            let mut area = 0.0;
            let mut shares: Vec<(u32, f64)> = Vec::with_capacity(VERTEX_WIDTH);
            assert!(
                edges_of[v].len() <= VERTEX_WIDTH,
                "a vertex has too many edges"
            );
            for (k, &e) in edges_of[v].iter().enumerate() {
                let e = e as usize;
                es[k] = e as u32;
                let m = self.edge_mid[e];
                sign[k] = dot(self.edge_t[e], cross(m, sub(m, p))).signum();
                let [c1, c2] = self.edge_cells[e];
                let ta = triangle_area(
                    p,
                    self.cell_center[c1 as usize],
                    self.cell_center[c2 as usize],
                );
                area += ta;
                for c in [c1, c2] {
                    match shares.iter_mut().find(|s| s.0 == c) {
                        Some(s) => s.1 += ta / 2.0,
                        None => shares.push((c, ta / 2.0)),
                    }
                }
            }
            let mut cells = [0u32; VERTEX_WIDTH];
            let mut weight = [0.0; VERTEX_WIDTH];
            for (k, &(c, w)) in shares.iter().enumerate() {
                cells[k] = c;
                weight[k] = w / area;
            }
            self.vert_edges.push(es);
            self.vert_sign.push(sign);
            self.vert_area.push(area);
            self.vert_cells.push(cells);
            self.vert_weight.push(weight);
        }
    }

    fn build_reconstruction(&mut self) {
        for i in 0..self.cells {
            let c = self.cell_center[i];
            let helper = if c[2].abs() < 0.9 {
                [0.0, 0.0, 1.0]
            } else {
                [1.0, 0.0, 0.0]
            };
            let e1 = normalize(cross(helper, c));
            let e2 = cross(c, e1);
            let mut out = [[[0.0; 4]; 2]; 2];
            let mut vectors = [[[0.0; 3]; 4]; 2];
            for (pass, per_edge) in [&self.edge_t, &self.edge_n].into_iter().enumerate() {
                // M is 4×2. Its normal matrix is 2×2.
                let m: [[f64; 2]; 4] = std::array::from_fn(|k| {
                    let v = per_edge[self.cell_edges[i][k] as usize];
                    [dot(v, e1), dot(v, e2)]
                });
                let (mut a, mut b, mut d) = (0.0, 0.0, 0.0);
                for row in &m {
                    a += row[0] * row[0];
                    b += row[0] * row[1];
                    d += row[1] * row[1];
                }
                let det = a * d - b * b;
                for k in 0..4 {
                    out[pass][0][k] = (d * m[k][0] - b * m[k][1]) / det;
                    out[pass][1][k] = (-b * m[k][0] + a * m[k][1]) / det;
                    vectors[pass][k] = add(scale(e1, out[pass][0][k]), scale(e2, out[pass][1][k]));
                }
            }
            self.basis.push([e1, e2]);
            self.p_cov.push(out[0]);
            self.p_nrm.push(out[1]);
            self.rec_cov.push(vectors[0]);
            self.rec_nrm.push(vectors[1]);
        }
    }
}

/// The weight of the exactness in the least squares of the weights of the
/// vorticity term.
const CORIOLIS_PENALTY: f64 = 10.0;
/// The pull of the weights of the vorticity term toward their start.
const CORIOLIS_PULL: f64 = 1e-5;
/// The relative residual and the most iterations of the least squares of
/// the weights.
const CORIOLIS_TOLERANCE: f64 = 1e-6;
const CORIOLIS_ITERATIONS: usize = 4000;

/// `R` rows of six weights for each edge, times the weights of each edge.
fn apply_rows<const R: usize>(a: &[[[f64; 6]; R]], w: &[[f64; 6]]) -> Vec<f64> {
    let mut out = vec![0.0; R * a.len()];
    for (e, a) in a.iter().enumerate() {
        for r in 0..R {
            out[R * e + r] = (0..6).map(|j| a[r][j] * w[e][j]).sum();
        }
    }
    out
}

/// The transpose of [`apply_rows`].
fn rows_t<const R: usize>(a: &[[[f64; 6]; R]], lam: &[f64]) -> Vec<[f64; 6]> {
    a.iter()
        .enumerate()
        .map(|(e, a)| std::array::from_fn(|j| (0..R).map(|r| a[r][j] * lam[R * e + r]).sum()))
        .collect()
}

/// Solves `A x = b` for a symmetric positive semidefinite `A` by conjugate
/// gradients from the given `x`, until the residual is at most `goal`.
/// Returns the iterations.
fn conjugate_gradients(
    apply: impl Fn(&[f64]) -> Vec<f64>,
    b: &[f64],
    x: &mut [f64],
    goal: f64,
    most: usize,
) -> usize {
    let dotv = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let ax = apply(x);
    let mut r: Vec<f64> = b.iter().zip(&ax).map(|(b, a)| b - a).collect();
    let mut p = r.clone();
    let mut rr = dotv(&r, &r);
    for it in 0..most {
        if rr <= goal * goal {
            return it;
        }
        let ap = apply(&p);
        let alpha = rr / dotv(&p, &ap);
        for i in 0..x.len() {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
        }
        let next = dotv(&r, &r);
        let beta = next / rr;
        rr = next;
        for i in 0..x.len() {
            p[i] = r[i] + beta * p[i];
        }
    }
    most
}
