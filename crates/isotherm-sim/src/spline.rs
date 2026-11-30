//! The weights of a cubic B-spline over the cells of a grid, for the
//! places of a finer square grid on each face.

use crate::grid::{FACES, Grid, face_dir};

/// The places past each face edge in the table of cells.
pub(crate) const MARGIN: usize = 2;

/// The cells around a place, with the weight of each.
pub(crate) type Corners = [(usize, f32); 16];

/// The weights of the uniform cubic B-spline at the cells `i − 1` to
/// `i + 2`, for a place at `i + t`.
pub(crate) fn spline(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    let u = 1.0 - t;
    [
        u * u * u / 6.0,
        (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0,
        (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0,
        t3 / 6.0,
    ]
}

/// The tables of the spline from the cells of a grid to the texels of a
/// grid of `face_size` by `face_size` on each face.
#[derive(Clone, Debug)]
pub(crate) struct SplineTable {
    n: usize,
    /// The cell at each place `(i + MARGIN, j + MARGIN)` of each face,
    /// with `i` and `j` from `−MARGIN` to `n + MARGIN − 1`. A place past the
    /// face edge gives the cell of the next face there.
    cells: Vec<u32>,
    /// The first of the four cells of the spline and the weight of each,
    /// for each column or row of texels.
    axis: Vec<(i32, [f32; 4])>,
}

impl SplineTable {
    pub(crate) fn new(grid: &Grid, face_size: usize) -> SplineTable {
        let n = grid.n();
        let flat =
            |i: isize| ((i as f64 + 0.5) / n as f64 * 2.0 - 1.0) * std::f64::consts::FRAC_PI_4;
        let (lo, hi) = (-(MARGIN as isize), (n + MARGIN) as isize);
        let mut cells = Vec::with_capacity(FACES * (n + 2 * MARGIN) * (n + 2 * MARGIN));
        for face in 0..FACES {
            for j in lo..hi {
                for i in lo..hi {
                    let inside = |k: isize| (0..n as isize).contains(&k);
                    let cell = if inside(i) && inside(j) {
                        grid.index(face, i as usize, j as usize)
                    } else {
                        grid.cell_of(face_dir(face, flat(i).tan(), flat(j).tan()))
                    };
                    cells.push(cell as u32);
                }
            }
        }
        let axis = (0..face_size)
            .map(|t| {
                let c = (t as f64 + 0.5) * n as f64 / face_size as f64 - 0.5;
                let i0 = c.floor();
                (i0 as i32, spline((c - i0) as f32))
            })
            .collect();
        SplineTable { n, cells, axis }
    }

    /// The width of the table of cells of a face.
    pub(crate) fn width(&self) -> usize {
        self.n + 2 * MARGIN
    }

    /// The table of cells of all faces, with the margin counted in.
    pub(crate) fn cells(&self) -> &[u32] {
        &self.cells
    }

    /// The first cell and the weights of each column or row.
    pub(crate) fn axes(&self) -> &[(i32, [f32; 4])] {
        &self.axis
    }

    /// The first cell of the spline and its weights of column or row `t`.
    pub(crate) fn axis(&self, t: usize) -> (i32, [f32; 4]) {
        self.axis[t]
    }

    /// The cell of the place `(col, row)` of the table of a face, with the
    /// margin counted in.
    pub(crate) fn cell(&self, face: usize, row: usize, col: usize) -> usize {
        let w = self.width();
        self.cells[face * w * w + row * w + col] as usize
    }

    /// The 4 by 4 cells around a texel, with the weights of the cubic
    /// B-spline on their centers.
    pub(crate) fn corners(&self, face: usize, x: usize, y: usize) -> Corners {
        let (i, wx) = self.axis[x];
        let (j, wy) = self.axis[y];
        let m = MARGIN as i32;
        std::array::from_fn(|k| {
            let (di, dj) = ((k % 4) as i32, (k / 4) as i32);
            let row = (j - 1 + dj + m) as usize;
            let col = (i - 1 + di + m) as usize;
            (self.cell(face, row, col), wx[k % 4] * wy[k / 4])
        })
    }

    pub(crate) fn heap_bytes(&self) -> u64 {
        (self.cells.capacity() * 4 + self.axis.capacity() * size_of::<(i32, [f32; 4])>()) as u64
    }

    /// The bytes of the table of cells of a grid of face size `n`.
    pub(crate) fn cells_bytes(n: usize) -> u64 {
        (FACES * (n + 2 * MARGIN) * (n + 2 * MARGIN)) as u64 * 4
    }

    /// The bytes of the axis table of `face_size` texels.
    pub(crate) fn axis_bytes(face_size: usize) -> u64 {
        face_size as u64 * size_of::<(i32, [f32; 4])>() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weights_of_a_place_sum_to_one() {
        let grid = Grid::new(8);
        let table = SplineTable::new(&grid, 24);
        for (face, x, y) in [(0, 0, 0), (2, 23, 5), (5, 11, 23), (3, 7, 7)] {
            let sum: f32 = table.corners(face, x, y).iter().map(|c| c.1).sum();
            assert!((sum - 1.0).abs() < 1e-5, "{sum}");
        }
    }

    #[test]
    fn the_spline_of_a_constant_is_the_constant() {
        let grid = Grid::new(8);
        let table = SplineTable::new(&grid, 24);
        let value = vec![3.25_f32; grid.len()];
        for face in 0..FACES {
            for y in 0..24 {
                for x in 0..24 {
                    let v: f32 = table
                        .corners(face, x, y)
                        .iter()
                        .map(|&(c, w)| w * value[c])
                        .sum();
                    assert!((v - 3.25).abs() < 1e-5, "{v}");
                }
            }
        }
    }
}
