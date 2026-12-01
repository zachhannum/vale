//! The precipitation of the fine grid from the precipitation of a coarse
//! grid and the wind over the terrain: the upslope source of Smith and
//! Barstad (2004), with the water of each coarse cell conserved.

use crate::grid::Grid;

/// The cells of the fine grid in each cell of a coarse grid.
pub struct Blocks {
    /// The coarse cell of each fine cell.
    block: Vec<u32>,
    count: usize,
    /// The area of each coarse cell, on the unit sphere.
    area: Vec<f64>,
    sums: Vec<[f64; 3]>,
}

impl Blocks {
    /// The blocks of a coarse grid of face size `coarse`, which divides
    /// the face size of `grid`.
    pub fn new(grid: &Grid, coarse: usize) -> Blocks {
        let n = grid.n();
        assert!(coarse > 0 && n.is_multiple_of(coarse));
        let k = n / coarse;
        let count = 6 * coarse * coarse;
        let block: Vec<u32> = (0..grid.len())
            .map(|i| {
                let (face, x, y) = grid.face_xy(i);
                ((face * coarse + y / k) * coarse + x / k) as u32
            })
            .collect();
        let mut area = vec![0.0; count];
        for (i, &b) in block.iter().enumerate() {
            area[b as usize] += grid.area(i);
        }
        Blocks {
            block,
            count,
            area,
            sums: vec![[0.0; 3]; count],
        }
    }

    /// The precipitation `out` of each fine cell, in kg/(m² s). `coarse` is
    /// the precipitation of the coarse grid at each fine cell, constant in
    /// each coarse cell or not: its mean over the coarse cell is the water
    /// that falls there. `upslope` is `u·∇z_s`, in m/s, and `weight` is
    /// `C_w = ρ_a q_s`, in kg/m³, of each fine cell. Each fine cell gets
    /// `P̂ = max(0, P_c + C_w (w − w̄))`, with `P_c` and `w̄` the means of the
    /// coarse cell, scaled so that the coarse cell keeps its water.
    pub fn downscale(
        &mut self,
        grid: &Grid,
        coarse: &[f64],
        upslope: &[f64],
        weight: &[f64],
        out: &mut [f64],
    ) {
        for s in &mut self.sums {
            *s = [0.0; 3];
        }
        for (i, &b) in self.block.iter().enumerate() {
            let a = grid.area(i);
            let s = &mut self.sums[b as usize];
            s[0] += a * coarse[i];
            s[1] += a * upslope[i];
        }
        for (i, &b) in self.block.iter().enumerate() {
            let b = b as usize;
            let mean = self.sums[b][0] / self.area[b];
            let lift = self.sums[b][1] / self.area[b];
            out[i] = (mean + weight[i] * (upslope[i] - lift)).max(0.0);
            self.sums[b][2] += grid.area(i) * out[i];
        }
        for (i, &b) in self.block.iter().enumerate() {
            let s = self.sums[b as usize];
            out[i] = if s[2] > 0.0 {
                out[i] * s[0] / s[2]
            } else {
                s[0] / self.area[b as usize]
            };
        }
    }

    /// The number of coarse cells.
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn heap_bytes(&self) -> u64 {
        (self.block.capacity() * 4 + self.area.capacity() * 8 + self.sums.capacity() * 24) as u64
    }
}

/// The heap bytes of the coarse cells of [`Blocks`] for a model of face
/// size `n`, beside its table of the coarse cell of each fine cell.
pub fn bytes(n: usize) -> u64 {
    let coarse = crate::air::dynamics_size(n);
    (6 * coarse * coarse * 32) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(grid: &Grid, p: &[f64]) -> f64 {
        (0..grid.len()).map(|i| grid.area(i) * p[i]).sum()
    }

    #[test]
    fn the_windward_slope_gets_more_and_the_coarse_cell_keeps_its_water() {
        let grid = Grid::new(8);
        let mut blocks = Blocks::new(&grid, 2);
        let n = grid.len();
        let coarse = vec![3e-5; n];
        // A slope that climbs in x on each face.
        let upslope: Vec<f64> = (0..n)
            .map(|i| {
                let (_, x, _) = grid.face_xy(i);
                if x % 4 < 2 { 0.02 } else { -0.02 }
            })
            .collect();
        let weight = vec![0.02; n];
        let mut out = vec![0.0; n];
        blocks.downscale(&grid, &coarse, &upslope, &weight, &mut out);
        assert!((total(&grid, &out) - total(&grid, &coarse)).abs() < 1e-12 * total(&grid, &coarse));
        let wind = grid.index(0, 0, 0);
        let lee = grid.index(0, 2, 0);
        assert!(out[wind] > coarse[wind] && out[lee] < coarse[lee]);
        // Dry air gives no rain on a slope.
        let dry = vec![0.0; n];
        blocks.downscale(&grid, &dry, &upslope, &weight, &mut out);
        assert!(out.iter().all(|&p| p == 0.0));
    }

    #[test]
    fn the_rain_of_a_coarse_cell_does_not_grow_with_the_fine_grid() {
        // A ridge of the same height on two fine grids: the finer grid
        // has steeper slopes, and each coarse cell keeps its water.
        for n in [16, 32, 64] {
            let grid = Grid::new(n);
            let mut blocks = Blocks::new(&grid, 8);
            let k = n / 8;
            let len = grid.len();
            let coarse = vec![2e-5; len];
            let upslope: Vec<f64> = (0..len)
                .map(|i| {
                    let (_, x, _) = grid.face_xy(i);
                    if x % k < k / 2 {
                        0.01 * k as f64
                    } else {
                        -0.01 * k as f64
                    }
                })
                .collect();
            let weight = vec![0.02; len];
            let mut out = vec![0.0; len];
            blocks.downscale(&grid, &coarse, &upslope, &weight, &mut out);
            let t = total(&grid, &coarse);
            assert!((total(&grid, &out) - t).abs() < 1e-12 * t, "{n}");
            let most = out.iter().cloned().fold(0.0, f64::max);
            assert!(most <= 2.2 * 2e-5, "{n} {most}");
        }
    }
}
