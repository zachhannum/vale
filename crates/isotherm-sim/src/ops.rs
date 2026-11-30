//! The finite-volume operators of the grid, on the unit sphere. On a sphere
//! of radius `R`, divide the gradient, the divergence, and the advection by
//! `R`, and the Laplacian by `R²`.
//!
//! Neighbor cells across a face edge are not centered on the edge, so a
//! value at an edge is the mean of the two linear reconstructions from the
//! cells on its sides, not the mean of the two cell values.

use crate::grid::{Grid, Vector, add, dot, scale, sub};

/// The operators of one grid, with scratch space.
pub struct Ops<'g> {
    grid: &'g Grid,
    gradient: Vec<Vector>,
    components: [Vec<Vector>; 3],
    limiter: Vec<f64>,
}

impl<'g> Ops<'g> {
    pub fn new(grid: &'g Grid) -> Ops<'g> {
        let n = grid.len();
        Ops {
            grid,
            gradient: vec![[0.0; 3]; n],
            components: std::array::from_fn(|_| vec![[0.0; 3]; n]),
            limiter: vec![1.0; n],
        }
    }

    pub fn grid(&self) -> &'g Grid {
        self.grid
    }

    /// The gradient of `q` at each cell, as a tangent vector.
    pub fn gradient(&mut self, q: &[f64], out: &mut [Vector]) {
        gradient(self.grid, q, out);
    }

    /// The divergence of the tangent field `u`.
    pub fn divergence(&mut self, u: &[Vector], out: &mut [f64]) {
        let grid = self.grid;
        let mut component = vec![0.0; grid.len()];
        for (c, grads) in self.components.iter_mut().enumerate() {
            for (value, v) in component.iter_mut().zip(u) {
                *value = v[c];
            }
            gradient(grid, &component, grads);
        }
        for (i, out) in out.iter_mut().enumerate() {
            let mut sum = 0.0;
            for e in grid.edges(i) {
                let u_e = self.edge_vector(u, i, e.neighbor as usize, e.back as usize, e);
                sum += e.length * dot(u_e, e.normal);
            }
            *out = sum / grid.area(i);
        }
    }

    /// `∇·(k ∇q)`, with `k = 1` if it is `None`. The flux through an edge
    /// is the mean gradient, with its part along the line between the two
    /// centers replaced by the difference of the two values.
    pub fn laplacian(&mut self, q: &[f64], k: Option<&[f64]>, out: &mut [f64]) {
        laplacian(self.grid, q, k, &mut self.gradient, out);
    }

    /// `−∇·(u q)`, with second-order upwind values at the edges. With
    /// `limit`, the Barth–Jespersen limiter keeps each edge value within the
    /// range of the cell and its neighbors.
    pub fn advection(&mut self, q: &[f64], u: &[Vector], limit: bool, out: &mut [f64]) {
        let grid = self.grid;
        let n = grid.len();
        let mut component = vec![0.0; n];
        for (c, grads) in self.components.iter_mut().enumerate() {
            for (value, v) in component.iter_mut().zip(u) {
                *value = v[c];
            }
            gradient(grid, &component, grads);
        }
        gradient(grid, q, &mut self.gradient);
        if limit {
            for i in 0..n {
                self.limiter[i] = barth_jespersen(grid, q, &self.gradient, i);
            }
        } else {
            self.limiter.fill(1.0);
        }
        for (i, out) in out.iter_mut().enumerate() {
            let mut sum = 0.0;
            for e in grid.edges(i) {
                let j = e.neighbor as usize;
                let speed = dot(self.edge_vector(u, i, j, e.back as usize, e), e.normal);
                let value = if speed >= 0.0 {
                    q[i] + self.limiter[i] * dot(self.gradient[i], e.mid_offset)
                } else {
                    let back = &grid.edges(j)[e.back as usize];
                    q[j] + self.limiter[j] * dot(self.gradient[j], back.mid_offset)
                };
                sum += e.length * speed * value;
            }
            *out = -sum / grid.area(i);
        }
    }

    /// The vector field `u` at the midpoint of an edge, from the
    /// reconstructions of its components in the two cells.
    fn edge_vector(
        &self,
        u: &[Vector],
        i: usize,
        j: usize,
        back: usize,
        e: &crate::Edge,
    ) -> Vector {
        let r_j = self.grid.edges(j)[back].mid_offset;
        let c = &self.components;
        let at = |cell: usize, r: Vector| -> Vector {
            std::array::from_fn(|k| u[cell][k] + dot(c[k][cell], r))
        };
        scale(add(at(i, e.mid_offset), at(j, r_j)), 0.5)
    }
}

/// The Laplacian of [`Ops::laplacian`], with `g` as scratch space for the
/// gradient.
pub fn laplacian(grid: &Grid, q: &[f64], k: Option<&[f64]>, g: &mut [Vector], out: &mut [f64]) {
    gradient(grid, q, g);
    for (i, out) in out.iter_mut().enumerate() {
        let mut sum = 0.0;
        for e in grid.edges(i) {
            let j = e.neighbor as usize;
            let mean = scale(add(g[i], g[j]), 0.5);
            let along = (q[j] - q[i]) / e.distance - dot(mean, e.tangent);
            let g_e = add(mean, scale(e.tangent, along));
            let k_e = k.map_or(1.0, |k| 0.5 * (k[i] + k[j]));
            sum += e.length * k_e * dot(g_e, e.normal);
        }
        *out = sum / grid.area(i);
    }
}

/// The entries of each row of a [`Stencil`]: the cell, its 4 neighbors, and
/// the 8 cells next to those.
pub const STENCIL_WIDTH: usize = 13;

/// The Laplacian of [`laplacian`] with `k = 1`, as a sparse matrix with a
/// fixed row width. The row of a cell holds the cell, its neighbors, and
/// their neighbors. A row with fewer cells has entries of weight 0.
///
/// The coefficient of the Laplacian can differ between the two hemispheres.
/// The coefficient of an edge is the mean of the coefficients of its two
/// cells. A row whose edges are all in one hemisphere scales by the
/// coefficient of that hemisphere. The few rows near the equator keep their
/// part of each hemisphere.
#[derive(Clone, Debug)]
pub struct Stencil {
    columns: Vec<[u32; STENCIL_WIDTH]>,
    weights: Vec<[f64; STENCIL_WIDTH]>,
    /// The hemisphere of each row: 0 south, 1 north, 2 both.
    class: Vec<u8>,
    /// The rows of both hemispheres: the row, its weights with the
    /// coefficient 1, and the part of those weights from the north.
    mixed: Vec<(u32, [f64; STENCIL_WIDTH], [f64; STENCIL_WIDTH])>,
    /// The factor of the rows of each class.
    factor: [f64; 3],
}

impl Stencil {
    pub fn new(grid: &Grid) -> Stencil {
        let n = grid.len();
        let mut columns = Vec::with_capacity(n);
        let mut weights = Vec::with_capacity(n);
        let mut row: Vec<(u32, f64)> = Vec::with_capacity(32);
        fn add(row: &mut Vec<(u32, f64)>, cell: usize, w: f64) {
            match row.iter_mut().find(|(c, _)| *c as usize == cell) {
                Some((_, v)) => *v += w,
                None => row.push((cell as u32, w)),
            }
        }
        // `s` times the gradient of cell `c` dotted with `m`.
        let add_gradient = |row: &mut Vec<(u32, f64)>, c: usize, m: Vector, s: f64| {
            for (e, w) in grid.edges(c).iter().zip(grid.lsq(c)) {
                let coefficient = s * dot(m, *w);
                add(row, e.neighbor as usize, coefficient);
                add(row, c, -coefficient);
            }
        };
        // The share of the north in the coefficient of each cell.
        let north = |c: usize| if grid.center(c)[2] > 0.0 { 1.0 } else { 0.0 };
        let mut class = Vec::with_capacity(n);
        let mut mixed = Vec::new();
        for i in 0..n {
            // The row with the coefficient 1, then the part of the north.
            let mut rows = [[0.0; STENCIL_WIDTH]; 2];
            let mut c = [i as u32; STENCIL_WIDTH];
            for (pass, out) in rows.iter_mut().enumerate() {
                row.clear();
                add(&mut row, i, 0.0);
                let scale_i = 1.0 / grid.area(i);
                for e in grid.edges(i) {
                    let j = e.neighbor as usize;
                    let k = if pass == 0 {
                        1.0
                    } else {
                        0.5 * (north(i) + north(j))
                    };
                    let nt = dot(e.normal, e.tangent);
                    let m = sub(e.normal, scale(e.tangent, nt));
                    let s = k * e.length * scale_i;
                    add(&mut row, j, s * nt / e.distance);
                    add(&mut row, i, -s * nt / e.distance);
                    add_gradient(&mut row, i, m, 0.5 * s);
                    add_gradient(&mut row, j, m, 0.5 * s);
                }
                assert!(row.len() <= STENCIL_WIDTH, "a row has {} cells", row.len());
                for (k, &(cell, weight)) in row.iter().enumerate() {
                    c[k] = cell;
                    out[k] = weight;
                }
            }
            let shares: Vec<f64> = grid
                .edges(i)
                .iter()
                .map(|e| 0.5 * (north(i) + north(e.neighbor as usize)))
                .collect();
            class.push(if shares.iter().all(|&k| k == 1.0) {
                1
            } else if shares.iter().all(|&k| k == 0.0) {
                0
            } else {
                mixed.push((i as u32, rows[0], rows[1]));
                2
            });
            columns.push(c);
            weights.push(rows[0]);
        }
        mixed.shrink_to_fit();
        Stencil {
            columns,
            weights,
            class,
            mixed,
            factor: [1.0; 3],
        }
    }

    /// Sets the coefficient of the Laplacian in each hemisphere.
    pub fn set_hemispheres(&mut self, north: f64, south: f64) {
        self.factor = [south, north, 1.0];
        for (row, base, part) in &self.mixed {
            let w = &mut self.weights[*row as usize];
            for k in 0..STENCIL_WIDTH {
                w[k] = south * base[k] + (north - south) * part[k];
            }
        }
    }

    /// The cells of each row. The first entry of a row is the cell.
    pub fn columns(&self) -> &[[u32; STENCIL_WIDTH]] {
        &self.columns
    }

    /// The weights of each row at the current factors of the hemispheres.
    /// [`Stencil::set_hemispheres`] rewrites the rows of both hemispheres.
    /// [`Stencil::apply`] multiplies each row by the factor of its class.
    pub fn weights(&self) -> &[[f64; STENCIL_WIDTH]] {
        &self.weights
    }

    /// The hemisphere of each row: 0 south, 1 north, 2 both.
    pub fn class(&self) -> &[u8] {
        &self.class
    }

    /// The rows of both hemispheres: the row, its weights with the
    /// coefficient 1, and the part of those weights from the north.
    pub fn mixed(&self) -> &[(u32, [f64; STENCIL_WIDTH], [f64; STENCIL_WIDTH])] {
        &self.mixed
    }

    /// `out = ∇²q`.
    pub fn apply(&self, q: &[f64], out: &mut [f64]) {
        for (((out, c), w), class) in out
            .iter_mut()
            .zip(&self.columns)
            .zip(&self.weights)
            .zip(&self.class)
        {
            let mut sum = 0.0;
            for k in 0..STENCIL_WIDTH {
                sum += w[k] * q[c[k] as usize];
            }
            *out = sum * self.factor[*class as usize];
        }
    }

    /// The weight of the cell itself in its row. The first entry of a row
    /// is the cell.
    pub fn diagonal(&self, i: usize) -> f64 {
        self.weights[i][0] * self.factor[self.class[i] as usize]
    }

    pub fn heap_bytes(&self) -> u64 {
        (self.columns.capacity() * size_of::<[u32; STENCIL_WIDTH]>()
            + self.weights.capacity() * size_of::<[f64; STENCIL_WIDTH]>()
            + self.class.capacity()
            + self.mixed.capacity()
                * size_of::<(u32, [f64; STENCIL_WIDTH], [f64; STENCIL_WIDTH])>()) as u64
    }

    /// The bytes of one row, without the few rows near the equator.
    pub const BYTES_PER_CELL: u64 = (STENCIL_WIDTH * 12 + 1) as u64;

    /// The bytes of the rows near the equator at face size `n`: the two rows
    /// of cells on each side of the equator on the four faces that it
    /// crosses.
    pub fn mixed_bytes(n: usize) -> u64 {
        (8 * n * size_of::<(u32, [f64; STENCIL_WIDTH], [f64; STENCIL_WIDTH])>()) as u64
    }
}

/// The least-squares gradient of `q`, on the unit sphere.
pub fn gradient(grid: &Grid, q: &[f64], out: &mut [Vector]) {
    for (i, out) in out.iter_mut().enumerate() {
        let mut g = [0.0; 3];
        for (e, w) in grid.edges(i).iter().zip(grid.lsq(i)) {
            g = add(g, scale(*w, q[e.neighbor as usize] - q[i]));
        }
        *out = g;
    }
}

/// The Barth–Jespersen factor of a cell, from 0 for a constant value to 1
/// for the full gradient.
fn barth_jespersen(grid: &Grid, q: &[f64], g: &[Vector], i: usize) -> f64 {
    let edges = grid.edges(i);
    let (mut lo, mut hi) = (q[i], q[i]);
    for e in edges {
        lo = lo.min(q[e.neighbor as usize]);
        hi = hi.max(q[e.neighbor as usize]);
    }
    let mut phi: f64 = 1.0;
    for e in edges {
        let delta = dot(g[i], e.mid_offset);
        if delta > 1e-300 {
            phi = phi.min((hi - q[i]) / delta);
        } else if delta < -1e-300 {
            phi = phi.min((lo - q[i]) / delta);
        }
    }
    phi.max(0.0)
}

/// The tangent part of a vector at the unit vector `c`.
pub fn tangent_part(v: Vector, c: Vector) -> Vector {
    sub(v, scale(c, dot(v, c)))
}
