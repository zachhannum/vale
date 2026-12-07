//! The finite-volume operators of the grid, on the unit sphere. On a sphere
//! of radius `R`, divide the gradient, the divergence, and the advection by
//! `R`, and the Laplacian by `R²`.
//!
//! Neighbor cells across a face edge are not centered on the edge, so a
//! value at an edge is the mean of the two linear reconstructions from the
//! cells on its sides, not the mean of the two cell values.

use crate::grid::{Grid, Vector, add, basis, cross, dot, gnomonic, normalize, scale, sub};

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
        Stencil::anisotropic(grid, 1.0)
    }

    /// [`Stencil::new`] with the factor `zonal` on the zonal part of the
    /// flux of each edge (loop switch).
    pub fn anisotropic(grid: &Grid, zonal: f64) -> Stencil {
        let n = grid.len();
        let mut columns = Vec::with_capacity(n);
        let mut weights = Vec::with_capacity(n);
        let mut row: Vec<(u32, f64)> = Vec::with_capacity(32);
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
                put(&mut row, i, 0.0);
                let scale_i = 1.0 / grid.area(i);
                for e in grid.edges(i) {
                    let j = e.neighbor as usize;
                    let k = if pass == 0 {
                        1.0
                    } else {
                        0.5 * (north(i) + north(j))
                    };
                    let k = k * {
                        let m = crate::grid::normalize(crate::grid::add(
                            grid.center(i),
                            grid.center(j),
                        ));
                        let z = m[2];
                        let up = [-z * m[0], -z * m[1], 1.0 - z * z];
                        let len = (up[0] * up[0] + up[1] * up[1] + up[2] * up[2])
                            .sqrt()
                            .max(1e-12);
                        let nn = dot(e.normal, up) / len;
                        nn * nn + zonal * (1.0 - nn * nn)
                    };
                    let nt = dot(e.normal, e.tangent);
                    let m = sub(e.normal, scale(e.tangent, nt));
                    let s = k * e.length * scale_i;
                    put(&mut row, j, s * nt / e.distance);
                    put(&mut row, i, -s * nt / e.distance);
                    add_gradient(grid, &mut row, i, m, 0.5 * s);
                    add_gradient(grid, &mut row, j, m, 0.5 * s);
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

    /// The flux operator `−∇·(A ∇q) + ∇·(B k×∇q)` on a sphere of radius
    /// `radius`, with `A` and `B` given in each cell. `k` is the unit
    /// vector up. The coefficient of an edge is the mean of the two cells.
    ///
    /// The `A` flux is that of [`Stencil::new`]. The flux of the `B` part
    /// through an edge is the difference of `q` between the two ends of the
    /// edge, with `q` at a corner the mean of the cells that meet there. The
    /// fluxes of the edges of a cell then cancel for a constant `B`, and an
    /// edge carries the same flux out of one cell and into the other. A
    /// constant `q` gives 0 in each row.
    pub fn damped(grid: &Grid, a: &[f64], b: &[f64], radius: f64) -> Stencil {
        let n = grid.len();
        let mut columns = Vec::with_capacity(n);
        let mut weights = Vec::with_capacity(n);
        let mut row: Vec<(u32, f64)> = Vec::with_capacity(32);
        // The corners of a cell at each end of its edges, in the order of
        // the edges, and the corners as `crate::solver::diagonals` orders
        // them: −x−y, +x−y, −x+y, +x+y.
        const ENDS: [[usize; 2]; 4] = [[0, 2], [1, 3], [0, 1], [2, 3]];
        for i in 0..n {
            row.clear();
            put(&mut row, i, 0.0);
            let c = grid.center(i);
            let edges = grid.edges(i);
            let scale_i = 1.0 / (grid.area(i) * radius * radius);
            // The cells that meet at each corner, and its direction.
            let diagonal = crate::solver::diagonals(grid, i);
            let meeting: [Vec<usize>; 4] = std::array::from_fn(|k| {
                let mut cells = vec![
                    i,
                    edges[k % 2].neighbor as usize,
                    edges[2 + k / 2].neighbor as usize,
                ];
                if diagonal[k] != u32::MAX {
                    cells.push(diagonal[k] as usize);
                }
                cells
            });
            let corner: [Vector; 4] = std::array::from_fn(|k| {
                normalize(
                    meeting[k]
                        .iter()
                        .fold([0.0; 3], |s, &j| add(s, grid.center(j))),
                )
            });
            for (k, e) in edges.iter().enumerate() {
                let j = e.neighbor as usize;
                let (a_e, b_e) = (0.5 * (a[i] + a[j]), 0.5 * (b[i] + b[j]));
                let nt = dot(e.normal, e.tangent);
                let m = sub(e.normal, scale(e.tangent, nt));
                let s = e.length * scale_i;
                put(&mut row, j, -a_e * s * nt / e.distance);
                put(&mut row, i, a_e * s * nt / e.distance);
                add_gradient(grid, &mut row, i, m, -0.5 * a_e * s);
                add_gradient(grid, &mut row, j, m, -0.5 * a_e * s);
                // The B flux runs along `n × k`, so the end of the edge on
                // that side counts with the sign +.
                let up = normalize(add(c, e.mid_offset));
                let along = cross(e.normal, up);
                let [first, second] = ENDS[k];
                let (start, end) = if dot(sub(corner[second], corner[first]), along) > 0.0 {
                    (first, second)
                } else {
                    (second, first)
                };
                for (corner, sign) in [(end, 1.0), (start, -1.0)] {
                    let cells = &meeting[corner];
                    for &cell in cells {
                        put(&mut row, cell, sign * b_e * scale_i / cells.len() as f64);
                    }
                }
            }
            assert!(row.len() <= STENCIL_WIDTH, "a row has {} cells", row.len());
            let mut cols = [i as u32; STENCIL_WIDTH];
            let mut w = [0.0; STENCIL_WIDTH];
            for (k, &(cell, weight)) in row.iter().enumerate() {
                cols[k] = cell;
                w[k] = weight;
            }
            columns.push(cols);
            weights.push(w);
        }
        Stencil {
            columns,
            weights,
            class: vec![0; n],
            mixed: Vec::new(),
            factor: [1.0; 3],
        }
    }

    /// A stencil from its rows: the cells and the weights of each row. The
    /// first entry of a row is the cell itself. A row with fewer cells
    /// repeats the cell, with the weight 0.
    pub fn from_rows(
        columns: Vec<[u32; STENCIL_WIDTH]>,
        weights: Vec<[f64; STENCIL_WIDTH]>,
    ) -> Stencil {
        assert_eq!(columns.len(), weights.len());
        for (i, c) in columns.iter().enumerate() {
            assert_eq!(c[0] as usize, i, "the first entry of a row is the cell");
        }
        let n = columns.len();
        Stencil {
            columns,
            weights,
            class: vec![0; n],
            mixed: Vec::new(),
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

    /// The factor of the rows of a class of [`Stencil::class`].
    pub fn factor_of(&self, class: u8) -> f64 {
        self.factor[class as usize]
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

    /// `out = q − c ∇²q`, in one pass.
    pub fn apply_shifted(&self, q: &[f64], c: f64, out: &mut [f64]) {
        for ((((out, cols), w), class), qi) in out
            .iter_mut()
            .zip(&self.columns)
            .zip(&self.weights)
            .zip(&self.class)
            .zip(q)
        {
            let mut sum = 0.0;
            for k in 0..STENCIL_WIDTH {
                sum += w[k] * q[cols[k] as usize];
            }
            let lap = sum * self.factor[*class as usize];
            *out = qi - c * lap;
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

/// Adds `w` to the entry of `cell` in a row.
fn put(row: &mut Vec<(u32, f64)>, cell: usize, w: f64) {
    match row.iter_mut().find(|(c, _)| *c as usize == cell) {
        Some((_, v)) => *v += w,
        None => row.push((cell as u32, w)),
    }
}

/// Adds `s` times the gradient of cell `c` dotted with `m` to a row.
fn add_gradient(grid: &Grid, row: &mut Vec<(u32, f64)>, c: usize, m: Vector, s: f64) {
    for (e, w) in grid.edges(c).iter().zip(grid.lsq(c)) {
        let coefficient = s * dot(m, *w);
        put(row, e.neighbor as usize, coefficient);
        put(row, c, -coefficient);
    }
}

/// The cells around a cell: its four neighbors, then the cells that touch
/// it at a corner. A cell at a corner of the cube has seven.
fn cells_around(grid: &Grid, i: usize) -> Vec<usize> {
    let direct: Vec<usize> = grid.edges(i).iter().map(|e| e.neighbor as usize).collect();
    let mut out = direct.clone();
    for &a in &direct {
        for e in grid.edges(a) {
            let c = e.neighbor as usize;
            if c == i || out.contains(&c) {
                continue;
            }
            let touching = direct
                .iter()
                .filter(|&&d| grid.edges(d).iter().any(|e| e.neighbor as usize == c))
                .count();
            if touching >= 2 {
                out.push(c);
            }
        }
    }
    out
}

/// A gradient that a weighted least-squares fit of a quadratic to the cells
/// around each cell gives, in the gnomonic plane of the cell. Its error is
/// of second order on every cell.
pub struct QuadraticGradient {
    /// The cells around each cell and the weight vector of the difference
    /// to each. An unused slot has the weight 0.
    weights: Vec<[(u32, Vector); 8]>,
}

impl QuadraticGradient {
    pub fn new(grid: &Grid) -> QuadraticGradient {
        let weights = (0..grid.len())
            .map(|i| {
                let c = grid.center(i);
                let (e1, e2) = basis(c);
                let around = cells_around(grid, i);
                let rows: Vec<([f64; 5], f64)> = around
                    .iter()
                    .map(|&j| {
                        let r = gnomonic(c, grid.center(j));
                        let (u, v) = (dot(r, e1), dot(r, e2));
                        ([u, v, u * u, u * v, v * v], 1.0 / (u * u + v * v))
                    })
                    .collect();
                let mut m = [[0.0; 5]; 5];
                for (row, w) in &rows {
                    for a in 0..5 {
                        for b in 0..5 {
                            m[a][b] += w * row[a] * row[b];
                        }
                    }
                }
                let inverse = invert5(m);
                let mut out = [(i as u32, [0.0; 3]); 8];
                for (slot, (&j, (row, w))) in out.iter_mut().zip(around.iter().zip(&rows)) {
                    let a: f64 = (0..5).map(|k| inverse[0][k] * row[k]).sum();
                    let b: f64 = (0..5).map(|k| inverse[1][k] * row[k]).sum();
                    *slot = (j as u32, scale(add(scale(e1, a), scale(e2, b)), *w));
                }
                out
            })
            .collect();
        QuadraticGradient { weights }
    }

    /// The gradient of `q`, on the unit sphere.
    pub fn apply(&self, q: &[f64], out: &mut [Vector]) {
        for (i, (out, weights)) in out.iter_mut().zip(&self.weights).enumerate() {
            let mut g = [0.0; 3];
            for &(j, w) in weights {
                g = add(g, scale(w, q[j as usize] - q[i]));
            }
            *out = g;
        }
    }

    pub fn heap_bytes(&self) -> u64 {
        (self.weights.capacity() * Self::BYTES_PER_CELL as usize) as u64
    }

    pub const BYTES_PER_CELL: u64 = 8 * 32;
}

/// The inverse of a symmetric positive definite 5 by 5 matrix, by
/// Gauss–Jordan elimination with partial pivoting.
fn invert5(mut m: [[f64; 5]; 5]) -> [[f64; 5]; 5] {
    let mut inv = [[0.0; 5]; 5];
    for (k, row) in inv.iter_mut().enumerate() {
        row[k] = 1.0;
    }
    for col in 0..5 {
        let pivot = (col..5)
            .max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))
            .expect("rows");
        m.swap(col, pivot);
        inv.swap(col, pivot);
        let d = m[col][col];
        for k in 0..5 {
            m[col][k] /= d;
            inv[col][k] /= d;
        }
        for row in 0..5 {
            if row != col {
                let f = m[row][col];
                for k in 0..5 {
                    m[row][k] -= f * m[col][k];
                    inv[row][k] -= f * inv[col][k];
                }
            }
        }
    }
    inv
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
pub(crate) fn barth_jespersen(grid: &Grid, q: &[f64], g: &[Vector], i: usize) -> f64 {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stencil_from_the_rows_of_another_gives_the_same_result() {
        let grid = Grid::new(8);
        let a = Stencil::new(&grid);
        let b = Stencil::from_rows(a.columns().to_vec(), a.weights().to_vec());
        let q: Vec<f64> = (0..grid.len()).map(|i| grid.center(i)[0].sin()).collect();
        let (mut x, mut y) = (vec![0.0; q.len()], vec![0.0; q.len()]);
        a.apply(&q, &mut x);
        b.apply(&q, &mut y);
        assert_eq!(x, y);
    }
}
