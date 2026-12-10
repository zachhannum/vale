//! The seasonal energy balance in harmonics of the year, after North and
//! Coakley (1979) and North, Cahalan, and Coakley (1981). Each harmonic `n`
//! of the temperature solves `(B + i n ω C) Tₙ − ∇·(D ∇Tₙ) = Fₙ` on the unit
//! sphere, with one sparse factorization for each harmonic.

use crate::Grid;
use crate::sparse_lu::SparseLu;

/// The number of harmonics of the year after the mean.
pub const HARMONICS: usize = 2;

/// The factored operators of the mean and of each harmonic. Each cell has
/// the temperature of its air, and a cell with a surface layer also has the
/// temperature of its surface. The surface exchange `γ (T_s − T_a)` couples
/// the two. The air radiates and diffuses, the surface only exchanges heat
/// with the air.
pub struct Ebm {
    mean: SparseLu,
    harmonics: Vec<SparseLu>,
    area: Vec<f64>,
    /// The index of the mixed layer of each sea cell among the unknowns.
    sea: Vec<Option<usize>>,
    unknowns: usize,
}

/// The layers of the balance: the heat capacity of the air of each cell,
/// and of the surface layer of a cell that has one, in J/(m² K), and the
/// surface exchange of each cell, in W/(m² K).
pub struct Layers<'a> {
    pub air: &'a [f64],
    pub mixed: &'a [Option<f64>],
    pub exchange: &'a [f64],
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
    /// harmonics. `advection` gives the inflow of air through each edge of
    /// each cell times the heat capacity of the air, in W/K on the unit
    /// sphere. `b` is the longwave feedback in W/(m² K), and `omega` the
    /// angular rate of the year.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        grid: &Grid,
        conductance: &[[f64; 4]],
        seasonal_conductance: &[[f64; 4]],
        advection: &[[f64; 4]],
        b: &[f64],
        layers: &Layers,
        omega: f64,
    ) -> Ebm {
        let cells = grid.len();
        let area = grid.areas().to_vec();
        let mut sea = vec![None; cells];
        let mut unknowns = cells;
        for (s, m) in sea.iter_mut().zip(layers.mixed) {
            if m.is_some() {
                *s = Some(unknowns);
                unknowns += 1;
            }
        }
        let mut points: Vec<[f64; 3]> = (0..cells).map(|i| grid.center(i)).collect();
        for i in 0..cells {
            if sea[i].is_some() {
                points.push(grid.center(i));
            }
        }
        // The rows of one operator, with `w(i, c)` the term `i n ω C A` of a
        // capacity `C`, as a pair of real unknowns for a harmonic.
        let rows = |cond: &[[f64; 4]], n: f64| {
            let pair = n > 0.0;
            let k = if pair { 2 } else { 1 };
            let mut rows: Vec<Vec<(u32, f64)>> = vec![Vec::new(); k * unknowns];
            let mut put = |r: usize, entries: Vec<(usize, f64)>, w: f64, partner: usize| {
                if pair {
                    let (x, y) = (2 * r, 2 * r + 1);
                    let mut rx: Vec<(u32, f64)> =
                        entries.iter().map(|&(c, v)| (2 * c as u32, v)).collect();
                    let mut ry: Vec<(u32, f64)> = entries
                        .iter()
                        .map(|&(c, v)| (2 * c as u32 + 1, v))
                        .collect();
                    rx.push((2 * partner as u32 + 1, -w));
                    ry.push((2 * partner as u32, w));
                    rows[x] = rx;
                    rows[y] = ry;
                } else {
                    rows[r] = entries.iter().map(|&(c, v)| (c as u32, v)).collect();
                }
            };
            for i in 0..cells {
                let mut diag = area[i] * b[i];
                let mut row = vec![];
                for ((e, c), a) in grid.edges(i).iter().zip(&cond[i]).zip(&advection[i]) {
                    diag += c + a;
                    row.push((e.neighbor as usize, -c - a));
                }
                let g = layers.exchange[i];
                if let Some(j) = sea[i] {
                    diag += area[i] * g;
                    row.push((j, -area[i] * g));
                }
                row.insert(0, (i, diag));
                put(i, row, area[i] * n * omega * layers.air[i], i);
                if let (Some(j), Some(c)) = (sea[i], layers.mixed[i]) {
                    let row = vec![(j, area[i] * g), (i, -area[i] * g)];
                    put(j, row, area[i] * n * omega * c, j);
                }
            }
            rows
        };
        let pts2: Vec<[f64; 3]> = points.iter().flat_map(|p| [*p, *p]).collect();
        let mean = SparseLu::new(rows(conductance, 0.0), points.clone(), u64::MAX)
            .expect("the mean balance");
        let harmonics = (1..=HARMONICS)
            .map(|n| {
                SparseLu::new(rows(seasonal_conductance, n as f64), pts2.clone(), u64::MAX)
                    .expect("a harmonic of the balance")
            })
            .collect();
        Ebm {
            mean,
            harmonics,
            area,
            sea,
            unknowns,
        }
    }

    /// The right side of the unknowns from the forcing of the air `fa` and
    /// of the mixed layer `fs` of each cell.
    fn gather<T: Copy + Default>(&self, fa: &[T], fs: &[T]) -> Vec<(T, f64)> {
        let mut x = vec![(T::default(), 0.0); self.unknowns];
        for i in 0..fa.len() {
            x[i] = (fa[i], self.area[i]);
            if let Some(j) = self.sea[i] {
                x[j] = (fs[i], self.area[i]);
            }
        }
        x
    }

    /// The air and the surface of each cell from the unknowns. A cell with
    /// no surface layer gives its air for both.
    fn scatter<T: Copy>(&self, x: &[T]) -> (Vec<T>, Vec<T>) {
        let cells = self.area.len();
        let air = x[..cells].to_vec();
        let surface = (0..cells)
            .map(|i| self.sea[i].map_or(x[i], |j| x[j]))
            .collect();
        (air, surface)
    }

    /// The mean temperature of the air and of the surface for the mean
    /// forcing of the air `fa` and of the mixed layer `fs`, in W/m².
    pub fn solve_mean(&self, fa: &[f64], fs: &[f64]) -> (Vec<f64>, Vec<f64>) {
        let mut x: Vec<f64> = self.gather(fa, fs).iter().map(|(f, a)| f * a).collect();
        let mut work = vec![0.0; x.len()];
        self.mean.solve(&mut x, &mut work);
        self.scatter(&x)
    }

    /// Harmonic `n`, from 1, of the air and of the surface temperature for
    /// harmonic `n` of the forcing.
    #[allow(clippy::type_complexity)]
    pub fn solve_harmonic(
        &self,
        n: usize,
        fa: &[(f64, f64)],
        fs: &[(f64, f64)],
    ) -> (Vec<(f64, f64)>, Vec<(f64, f64)>) {
        let mut x = Vec::with_capacity(2 * self.unknowns);
        for ((re, im), a) in self.gather(fa, fs) {
            x.push(re * a);
            x.push(im * a);
        }
        let mut work = vec![0.0; x.len()];
        self.harmonics[n - 1].solve(&mut x, &mut work);
        let pairs: Vec<(f64, f64)> = x.as_chunks::<2>().0.iter().map(|&[a, b]| (a, b)).collect();
        self.scatter(&pairs)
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
