//! The seasonal energy balance in harmonics of the year, after North and
//! Coakley (1979) and North, Cahalan, and Coakley (1981). Each harmonic `n`
//! of the temperature solves `(B + i n ω C) Tₙ − ∇·(D ∇Tₙ) = Fₙ` on the unit
//! sphere, with one sparse factorization for each harmonic.

use crate::Grid;
use crate::sparse_lu::SparseLu;

/// The number of harmonics of the year after the mean.
pub const HARMONICS: usize = 2;

/// The factored operators of the mean and of each harmonic.
pub struct Ebm {
    mean: SparseLu,
    harmonics: Vec<SparseLu>,
    area: Vec<f64>,
}

/// The time of the middle of month `m`, as a phase of the year in radians.
pub fn month_phase(m: usize) -> f64 {
    std::f64::consts::TAU * (m as f64 + 0.5) / 12.0
}

/// The ratio of the monthly mean of `cos(n ω t)` to its value at the middle
/// of the month.
pub fn month_mean_factor(n: usize) -> f64 {
    let x = std::f64::consts::PI * n as f64 / 12.0;
    if n == 0 { 1.0 } else { x.sin() / x }
}

/// The mean and the complex harmonics of twelve monthly means.
pub fn analyze(months: &[Vec<f64>; 12]) -> (Vec<f64>, Vec<Vec<(f64, f64)>>) {
    let cells = months[0].len();
    let mean = (0..cells)
        .map(|i| months.iter().map(|m| m[i]).sum::<f64>() / 12.0)
        .collect();
    let harmonics = (1..=HARMONICS)
        .map(|n| {
            let s = month_mean_factor(n);
            (0..cells)
                .map(|i| {
                    let (mut re, mut im) = (0.0, 0.0);
                    for (m, v) in months.iter().enumerate() {
                        let p = n as f64 * month_phase(m);
                        re += v[i] * p.cos();
                        im -= v[i] * p.sin();
                    }
                    (re / 6.0 / s, im / 6.0 / s)
                })
                .collect()
        })
        .collect();
    (mean, harmonics)
}

/// The twelve monthly means of a mean and its harmonics.
pub fn synthesize(mean: &[f64], harmonics: &[Vec<(f64, f64)>]) -> [Vec<f64>; 12] {
    std::array::from_fn(|m| {
        let mut out = mean.to_vec();
        for (k, h) in harmonics.iter().enumerate() {
            let n = k + 1;
            let s = month_mean_factor(n);
            let (sin, cos) = (n as f64 * month_phase(m)).sin_cos();
            for (o, &(re, im)) in out.iter_mut().zip(h) {
                *o += s * (re * cos - im * sin);
            }
        }
        out
    })
}

impl Ebm {
    /// Factors the operators. `conductance` gives `D L / d` for each edge of
    /// each cell in W/K on the unit sphere, for the mean and for the
    /// harmonics. `b` is the longwave feedback in W/(m² K), `capacity` the
    /// heat capacity in J/(m² K), and `omega` the angular rate of the year.
    pub fn new(
        grid: &Grid,
        conductance: &[[f64; 4]],
        seasonal_conductance: &[[f64; 4]],
        b: &[f64],
        capacity: &[f64],
        omega: f64,
    ) -> Ebm {
        let cells = grid.len();
        let area = grid.areas().to_vec();
        let points: Vec<[f64; 3]> = (0..cells).map(|i| grid.center(i)).collect();
        let mut rows = Vec::with_capacity(cells);
        for i in 0..cells {
            let mut row = vec![(i as u32, area[i] * b[i])];
            for (k, e) in grid.edges(i).iter().enumerate() {
                let c = conductance[i][k];
                row[0].1 += c;
                row.push((e.neighbor, -c));
            }
            rows.push(row);
        }
        let mean = SparseLu::new(rows, points.clone(), u64::MAX).expect("the mean balance");
        let harmonics = (1..=HARMONICS)
            .map(|n| {
                let mut rows = Vec::with_capacity(2 * cells);
                let mut pts = Vec::with_capacity(2 * cells);
                for i in 0..cells {
                    let w = area[i] * n as f64 * omega * capacity[i];
                    let (x, y) = (2 * i as u32, 2 * i as u32 + 1);
                    let mut rx = vec![(x, area[i] * b[i]), (y, -w)];
                    let mut ry = vec![(y, area[i] * b[i]), (x, w)];
                    for (k, e) in grid.edges(i).iter().enumerate() {
                        let c = seasonal_conductance[i][k];
                        rx[0].1 += c;
                        ry[0].1 += c;
                        rx.push((2 * e.neighbor, -c));
                        ry.push((2 * e.neighbor + 1, -c));
                    }
                    rows.push(rx);
                    rows.push(ry);
                    pts.push(points[i]);
                    pts.push(points[i]);
                }
                SparseLu::new(rows, pts, u64::MAX).expect("a harmonic of the balance")
            })
            .collect();
        Ebm {
            mean,
            harmonics,
            area,
        }
    }

    /// The mean temperature for the mean forcing `f`, in W/m².
    pub fn solve_mean(&self, f: &[f64]) -> Vec<f64> {
        let mut x: Vec<f64> = f.iter().zip(&self.area).map(|(f, a)| f * a).collect();
        let mut work = vec![0.0; x.len()];
        self.mean.solve(&mut x, &mut work);
        x
    }

    /// Harmonic `n`, from 1, of the temperature for harmonic `n` of the
    /// forcing.
    pub fn solve_harmonic(&self, n: usize, f: &[(f64, f64)]) -> Vec<(f64, f64)> {
        let mut x = Vec::with_capacity(2 * f.len());
        for (&(re, im), a) in f.iter().zip(&self.area) {
            x.push(re * a);
            x.push(im * a);
        }
        let mut work = vec![0.0; x.len()];
        self.harmonics[n - 1].solve(&mut x, &mut work);
        x.chunks_exact(2).map(|p| (p[0], p[1])).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analysis_and_synthesis_invert() {
        let months: [Vec<f64>; 12] = std::array::from_fn(|m| {
            let p = month_phase(m);
            vec![3.0 + 2.0 * p.cos() - 0.5 * (2.0 * p).sin()]
        });
        let (mean, h) = analyze(&months);
        let back = synthesize(&mean, &h);
        for m in 0..12 {
            assert!((back[m][0] - months[m][0]).abs() < 1e-9);
        }
    }
}
