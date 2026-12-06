//! The transport of the heat of each column by the rotational part of the
//! wind of the lower layer: first-order upwind steps in flux form, with the
//! flux of each edge from the streamfunction at its two ends.
//! `docs/isotherm/SCIENCE.md` gives the equations.

use crate::air::{Bands, MAX_ITERATIONS, Projection};
use crate::grid::{FACES, Grid, Vector, add, cross, dot, normalize, sub};
use crate::humidity::edge_wind;
use crate::solver::Solver;
use crate::zonal::BANDS;

/// The most sub-steps of the advection of a step.
pub const MAX_SUBSTEPS: usize = 32;
/// The largest share of the heat of a cell that leaves it in one sub-step.
const CFL: f64 = 0.8;
/// The f64 buffers of the transport for each cell.
pub const F64_PER_CELL: usize = 7;

/// The cells that meet at each of the four corners of a cell.
pub type CornerCells = [[u32; 4]; 4];
/// The corners at the end and the start of each of the four edges of a
/// cell.
pub type EdgeEnds = [[u8; 2]; 4];

/// The cells that meet at each corner of each cell, in increasing order,
/// with `u32::MAX` after the last one, and the corners at the end and the
/// start of each edge, along `n × k`.
pub struct Corners {
    cells: Vec<CornerCells>,
    ends: Vec<EdgeEnds>,
}

impl Corners {
    /// The heap bytes of the tables of a cell.
    pub const BYTES_PER_CELL: u64 = 72;

    pub fn new(grid: &Grid) -> Corners {
        // The corners of a cell at each end of its edges, in the order of
        // the edges, and the corners as `crate::solver::diagonals` orders
        // them: −x−y, +x−y, −x+y, +x+y.
        const ENDS: [[usize; 2]; 4] = [[0, 2], [1, 3], [0, 1], [2, 3]];
        let mut cells = Vec::with_capacity(grid.len());
        let mut ends = Vec::with_capacity(grid.len());
        for i in 0..grid.len() {
            let edges = grid.edges(i);
            let diagonal = crate::solver::diagonals(grid, i);
            let meeting: CornerCells = std::array::from_fn(|k| {
                let mut c = [
                    i as u32,
                    edges[k % 2].neighbor,
                    edges[2 + k / 2].neighbor,
                    diagonal[k],
                ];
                c.sort_unstable();
                c
            });
            let corner = |k: usize| {
                normalize(
                    meeting[k]
                        .iter()
                        .filter(|&&j| j != u32::MAX)
                        .fold([0.0; 3], |s, &j| add(s, grid.center(j as usize))),
                )
            };
            let c = grid.center(i);
            let edge_ends = std::array::from_fn(|k| {
                let e = &edges[k];
                let up = normalize(add(c, e.mid_offset));
                let along = cross(e.normal, up);
                let [first, second] = ENDS[k];
                if dot(sub(corner(second), corner(first)), along) > 0.0 {
                    [second as u8, first as u8]
                } else {
                    [first as u8, second as u8]
                }
            });
            cells.push(meeting);
            ends.push(edge_ends);
        }
        Corners { cells, ends }
    }

    /// The tables for the GPU: the cells of each corner of each cell, and
    /// the end and the start corner of each edge.
    pub fn tables(&self) -> (&[CornerCells], &[EdgeEnds]) {
        (&self.cells, &self.ends)
    }

    /// The streamfunction `psi` at corner `k` of cell `i`: the mean of the
    /// cells that meet there, summed in the order of the cells, so all of
    /// them get the same value.
    fn at(&self, psi: &[f64], i: usize, k: usize) -> f64 {
        let (mut sum, mut count) = (0.0, 0.0);
        for &j in &self.cells[i][k] {
            if j != u32::MAX {
                sum += psi[j as usize];
                count += 1.0;
            }
        }
        sum / count
    }

    /// The flux of the streamfunction `psi` out of cell `i` through its
    /// edge `k`, in m²/s: `ψ` at the end of the edge less `ψ` at its start.
    /// The two cells of an edge get fluxes of opposite sign, and the
    /// fluxes of a cell sum to 0 up to round-off.
    pub fn flux(&self, psi: &[f64], i: usize, k: usize) -> f64 {
        let [end, start] = self.ends[i][k];
        self.at(psi, i, usize::from(end)) - self.at(psi, i, usize::from(start))
    }

    pub fn heap_bytes(&self) -> u64 {
        (self.cells.capacity() * 64 + self.ends.capacity() * 8) as u64
    }
}

/// The diagonal of the solve of the streamfunction, relative to the factor
/// `1/R²` of the Laplacian. It fixes the free constant of the
/// streamfunction.
const POISSON_DIAGONAL: f64 = 1e-9;
/// The residual of the solve of the streamfunction, relative to its right
/// side.
const POISSON_TOLERANCE: f64 = 1e-10;

/// The streamfunction of the rotational part of a wind, from the vorticity
/// of the wind: `∇²ψ = ζ`.
pub struct Streamfunction {
    solver: Solver,
    vorticity: Vec<f64>,
    diag: Vec<f64>,
    ones: Vec<f64>,
    radius: f64,
}

impl Streamfunction {
    pub fn new(grid: &Grid, radius: f64) -> Streamfunction {
        let n = grid.len();
        Streamfunction {
            solver: Solver::new(grid),
            vorticity: vec![0.0; n],
            diag: vec![POISSON_DIAGONAL / (radius * radius); n],
            ones: vec![1.0; n],
            radius,
        }
    }

    /// Sets `psi`, in m²/s, to the streamfunction of `factor` times the
    /// wind `wind`, in m/s. The vorticity of a cell is the circulation of
    /// the wind at the midpoints of its edges, counterclockwise seen from
    /// above, over its area.
    pub fn solve(
        &mut self,
        grid: &Grid,
        wind: &[Vector],
        factor: f64,
        radius: f64,
        psi: &mut [f64],
    ) {
        debug_assert_eq!(radius, self.radius);
        let mut mean = 0.0;
        for i in 0..grid.len() {
            let c = grid.center(i);
            let mut circulation = 0.0;
            for (k, e) in grid.edges(i).iter().enumerate() {
                let up = normalize(add(c, e.mid_offset));
                let along = cross(up, e.normal);
                circulation += dot(edge_wind(grid, wind, i, k), along) * e.length;
            }
            self.vorticity[i] = factor * circulation / (grid.area(i) * radius);
            mean += self.vorticity[i] * grid.area(i);
        }
        let mean = mean / grid.areas().iter().sum::<f64>();
        // `−(1/R²) L ψ = −ζ`, with `L` the Laplacian of the unit sphere.
        for z in &mut self.vorticity {
            *z = mean - *z;
        }
        psi.fill(0.0);
        self.solver.solve_gmres(
            grid,
            &self.diag,
            1.0 / (radius * radius),
            &self.ones,
            &self.vorticity,
            psi,
            POISSON_TOLERANCE,
            MAX_ITERATIONS,
        );
    }

    pub fn heap_bytes(&self) -> u64 {
        self.solver.heap_bytes()
            + ((self.vorticity.capacity() + self.diag.capacity() + self.ones.capacity()) * 8) as u64
    }

    /// The heap bytes of a solve at face size `n`.
    pub fn bytes(n: usize) -> u64 {
        Solver::bytes(n) + Solver::krylov_bytes(n) + (3 * FACES * n * n * 8) as u64
    }
}

/// The transport of the heat of the columns.
pub struct Advection {
    corners: Corners,
    bands: Bands,
    projection: Projection,
    /// The flux of each edge, out of the cell, in m²/s.
    flux: Vec<[f64; 4]>,
    /// The temperature at the start of the step and of a sub-step.
    start: Vec<f64>,
    old: Vec<f64>,
    /// The change of the heat of each cell in the step, in J/m².
    change: Vec<f64>,
    substeps: usize,
    /// The largest share of the heat of a cell that left it in one
    /// sub-step in the last step, and the share of the change of heat that
    /// the removal of the zonal mean took.
    largest: f64,
    removed: f64,
    /// The most sub-steps, the largest share, and the sum of the removed
    /// shares and the count of the steps since [`Advection::take_log`].
    log: (usize, f64, f64, u32),
}

/// The sub-steps of a step of `dt` seconds for the largest outflow `rate`
/// of a cell, in 1/s, of the air alone.
pub fn substeps_for(rate: f64, dt: f64) -> usize {
    ((rate * dt / CFL).ceil() as usize).clamp(1, MAX_SUBSTEPS)
}

/// The largest outflow of the heat of the air of a cell, in 1/s, for the
/// streamfunction `psi` on `grid` of radius `radius`.
pub fn largest_rate(grid: &Grid, corners: &Corners, psi: &[f64], radius: f64) -> f64 {
    let mut worst: f64 = 0.0;
    for i in 0..grid.len() {
        let out: f64 = (0..4).map(|k| corners.flux(psi, i, k).max(0.0)).sum();
        worst = worst.max(out / (grid.area(i) * radius * radius));
    }
    worst
}

impl Advection {
    pub fn new(grid: &Grid) -> Advection {
        let n = grid.len();
        // As for the damped mode, a band is at least half a cell wide, so
        // the fit has a solution.
        let bands = Bands::with_count(grid, BANDS.min(2 * grid.n()));
        let projection = Projection::new(&bands, grid.areas());
        Advection {
            corners: Corners::new(grid),
            bands,
            projection,
            flux: vec![[0.0; 4]; n],
            start: vec![0.0; n],
            old: vec![0.0; n],
            change: vec![0.0; n],
            substeps: 1,
            largest: 0.0,
            removed: 0.0,
            log: (0, 0.0, 0.0, 0),
        }
    }

    pub fn corners(&self) -> &Corners {
        &self.corners
    }

    /// The bands of the fit that [`Advection::advect`] takes from the
    /// change of heat, and the normal equations of the fit.
    pub fn fit(&self) -> (&Bands, &Projection) {
        (&self.bands, &self.projection)
    }

    /// Sets the fluxes of the edges from the streamfunction `psi` of each
    /// cell, and the count of the sub-steps.
    pub fn prepare(&mut self, grid: &Grid, psi: &[f64], substeps: usize) {
        for i in 0..grid.len() {
            self.flux[i] = std::array::from_fn(|k| self.corners.flux(psi, i, k));
        }
        self.substeps = substeps;
    }

    /// Carries the temperature `t` of each cell, with the heat capacity
    /// `capacity` of each cell, for a step of `dt` seconds. The air of heat
    /// capacity `air` crosses the edges. Then the fit of the bands is
    /// taken from the change of heat, so the transport has no zonal mean.
    pub fn advect(
        &mut self,
        grid: &Grid,
        radius: f64,
        air: f64,
        capacity: &[f64],
        dt: f64,
        t: &mut [f64],
    ) {
        let h = dt / self.substeps as f64;
        let r2 = radius * radius;
        self.start.copy_from_slice(t);
        self.largest = 0.0;
        for _ in 0..self.substeps {
            self.old.copy_from_slice(t);
            for (i, t) in t.iter_mut().enumerate() {
                let mut gain = 0.0;
                let mut out = 0.0;
                for (k, e) in grid.edges(i).iter().enumerate() {
                    let phi = self.flux[i][k];
                    if phi > 0.0 {
                        gain -= phi * self.old[i];
                        out += phi;
                    } else {
                        gain -= phi * self.old[e.neighbor as usize];
                    }
                }
                let scale = h * air / (grid.area(i) * r2 * capacity[i]);
                self.largest = self.largest.max(scale * out);
                *t = self.old[i] + scale * gain;
            }
        }
        let mut total = 0.0;
        for i in 0..grid.len() {
            self.change[i] = capacity[i] * (t[i] - self.start[i]);
            total += grid.area(i) * self.change[i].abs();
        }
        self.old.copy_from_slice(&self.change);
        self.projection
            .remove(&self.bands, grid.areas(), &mut self.change);
        let mut removed = 0.0;
        for i in 0..grid.len() {
            removed += grid.area(i) * (self.old[i] - self.change[i]).abs();
            t[i] = self.start[i] + self.change[i] / capacity[i];
        }
        self.removed = if total > 0.0 { removed / total } else { 0.0 };
        let log = &mut self.log;
        log.0 = log.0.max(self.substeps);
        log.1 = log.1.max(self.largest);
        log.2 += self.removed;
        log.3 += 1;
    }

    /// A line with the most sub-steps, the largest share of the heat of a
    /// cell that left it in one sub-step, and the mean share of the change
    /// of heat that the removal of the zonal mean took, since the last
    /// call.
    pub fn take_log(&mut self) -> String {
        let (most, largest, removed, steps) = std::mem::take(&mut self.log);
        format!(
            "transport of heat: at most {most} sub-steps, largest share {largest:.3}, zonal mean {:.1} % of the change",
            100.0 * removed / f64::from(steps.max(1))
        )
    }

    /// The sub-steps of the last step.
    pub fn substeps(&self) -> usize {
        self.substeps
    }

    /// The largest share of the heat of a cell that left it in one
    /// sub-step of the last step.
    pub fn largest_share(&self) -> f64 {
        self.largest
    }

    /// The share of the change of heat of the last step that the removal
    /// of the zonal mean took, as a ratio of the area sums of their sizes.
    pub fn removed_share(&self) -> f64 {
        self.removed
    }

    pub fn heap_bytes(&self) -> u64 {
        ((self.flux.capacity() * 4
            + self.start.capacity()
            + self.old.capacity()
            + self.change.capacity())
            * 8) as u64
            + self.corners.heap_bytes()
            + self.bands.heap_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{scale, sub};

    const R: f64 = 6.371e6;
    const AIR: f64 = 1.0e7;

    /// The streamfunction `−U R (a · x)` of a solid-body rotation about the
    /// unit axis `a`, which moves at `U` m/s at its equator.
    fn solid_body(grid: &Grid, axis: Vector, speed: f64) -> Vec<f64> {
        (0..grid.len())
            .map(|i| -speed * R * dot(axis, grid.center(i)))
            .collect()
    }

    fn tilted() -> Vector {
        normalize([0.3, -0.5, 0.8])
    }

    /// The capacity of the air alone, or of 50 m of water on every third
    /// cell.
    fn capacities(n: usize) -> Vec<f64> {
        (0..n)
            .map(|i| if i % 3 == 0 { AIR + 2.0e8 } else { AIR })
            .collect()
    }

    #[test]
    fn the_fluxes_of_a_cell_sum_to_0_and_an_edge_carries_the_same_flux_both_ways() {
        let grid = Grid::new(16);
        let corners = Corners::new(&grid);
        let psi: Vec<f64> = (0..grid.len())
            .map(|i| {
                let c = grid.center(i);
                1e7 * (3.0 * c[0] * c[1] + c[2] * c[2] * c[0] + (5.0 * c[1]).sin())
            })
            .collect();
        for i in 0..grid.len() {
            let fluxes: [f64; 4] = std::array::from_fn(|k| corners.flux(&psi, i, k));
            let size: f64 = fluxes.iter().map(|f| f.abs()).sum();
            assert!(fluxes.iter().sum::<f64>().abs() <= 1e-12 * size.max(1.0));
            for (k, e) in grid.edges(i).iter().enumerate() {
                let back = corners.flux(&psi, e.neighbor as usize, usize::from(e.back));
                assert_eq!(fluxes[k], -back);
            }
        }
    }

    #[test]
    fn a_uniform_temperature_stays_uniform_under_a_tilted_solid_body_wind() {
        let grid = Grid::new(16);
        let mut advection = Advection::new(&grid);
        let psi = solid_body(&grid, tilted(), 20.0);
        let rate = largest_rate(&grid, advection.corners(), &psi, R);
        advection.prepare(&grid, &psi, substeps_for(rate, 86_400.0));
        assert!(advection.substeps() > 1);
        let capacity = capacities(grid.len());
        let mut t = vec![288.0; grid.len()];
        for _ in 0..30 {
            advection.advect(&grid, R, AIR, &capacity, 86_400.0, &mut t);
        }
        for x in t {
            assert!((x - 288.0).abs() < 1e-9, "{x}");
        }
    }

    #[test]
    fn the_heat_of_the_columns_is_conserved() {
        let grid = Grid::new(16);
        let mut advection = Advection::new(&grid);
        let mut psi = solid_body(&grid, tilted(), 15.0);
        for (i, p) in psi.iter_mut().enumerate() {
            let c = grid.center(i);
            *p += 3e6 * (4.0 * c[0]).sin() * (3.0 * c[1]).cos();
        }
        let rate = largest_rate(&grid, advection.corners(), &psi, R);
        advection.prepare(&grid, &psi, substeps_for(rate, 86_400.0));
        let capacity = capacities(grid.len());
        let mut t: Vec<f64> = (0..grid.len())
            .map(|i| {
                let c = grid.center(i);
                280.0 + 20.0 * c[0] - 10.0 * c[2] * c[2] + 5.0 * (7.0 * c[1]).sin()
            })
            .collect();
        let heat = |t: &[f64]| -> f64 {
            (0..t.len())
                .map(|i| grid.area(i) * capacity[i] * t[i])
                .sum()
        };
        let before = heat(&t);
        let start = t.clone();
        for _ in 0..10 {
            advection.advect(&grid, R, AIR, &capacity, 86_400.0, &mut t);
        }
        assert!(t != start);
        assert!(((heat(&t) - before) / before).abs() < 1e-13);
        assert!(advection.removed_share() > 0.0);
    }

    #[test]
    fn the_transport_has_no_zonal_mean() {
        let grid = Grid::new(16);
        let mut advection = Advection::new(&grid);
        // A wind with a north component, under a temperature that falls
        // to the north, would carry heat to the north.
        let psi = solid_body(&grid, [1.0, 0.0, 0.0], 15.0);
        let rate = largest_rate(&grid, advection.corners(), &psi, R);
        advection.prepare(&grid, &psi, substeps_for(rate, 86_400.0));
        let capacity = vec![AIR; grid.len()];
        let mut t: Vec<f64> = (0..grid.len())
            .map(|i| {
                let c = grid.center(i);
                280.0 - 30.0 * c[2] + 10.0 * c[1]
            })
            .collect();
        let start = t.clone();
        advection.advect(&grid, R, AIR, &capacity, 86_400.0, &mut t);
        let change: Vec<f64> = t.iter().zip(&start).map(|(a, b)| a - b).collect();
        let mut fit = change.clone();
        advection
            .projection
            .remove(&advection.bands, grid.areas(), &mut fit);
        let size: f64 = change.iter().map(|x| x.abs()).sum();
        let left: f64 = change.iter().zip(&fit).map(|(a, b)| (a - b).abs()).sum();
        assert!(size > 0.0 && left < 1e-9 * size, "{left} of {size}");
    }

    #[test]
    fn a_warm_spot_moves_east_under_a_west_wind() {
        let grid = Grid::new(24);
        let mut advection = Advection::new(&grid);
        let psi = solid_body(&grid, [0.0, 0.0, 1.0], 10.0);
        let rate = largest_rate(&grid, advection.corners(), &psi, R);
        advection.prepare(&grid, &psi, substeps_for(rate, 86_400.0));
        let capacity = vec![AIR; grid.len()];
        let spot = grid.cell_of(normalize([1.0, 0.0, 0.3]));
        let mut t = vec![280.0; grid.len()];
        t[spot] = 290.0;
        advection.advect(&grid, R, AIR, &capacity, 86_400.0, &mut t);
        // The center of the warm air moves east by about 864 km.
        let mut center = [0.0; 3];
        for (i, x) in t.iter().enumerate() {
            center = add(center, scale(grid.center(i), grid.area(i) * (x - 280.0)));
        }
        let east = normalize(cross([0.0, 0.0, 1.0], grid.center(spot)));
        let moved = dot(sub(normalize(center), grid.center(spot)), east) * R;
        assert!((500e3..1200e3).contains(&moved), "{moved}");
    }

    #[test]
    fn the_streamfunction_of_a_rotational_wind_returns_it_and_a_gradient_wind_has_none() {
        let grid = Grid::new(16);
        let mut solve = Streamfunction::new(&grid, R);
        // `Y = U R x y` and its winds `k × ∇Y` and `∇Y`.
        let y: Vec<f64> = (0..grid.len())
            .map(|i| {
                let c = grid.center(i);
                10.0 * R * c[0] * c[1]
            })
            .collect();
        let gradient: Vec<Vector> = (0..grid.len())
            .map(|i| {
                let c = grid.center(i);
                let g = [10.0 * c[1], 10.0 * c[0], 0.0];
                sub(g, scale(c, dot(g, c)))
            })
            .collect();
        let rotational: Vec<Vector> = (0..grid.len())
            .map(|i| cross(grid.center(i), gradient[i]))
            .collect();
        let mut psi = vec![0.0; grid.len()];
        solve.solve(&grid, &rotational, 1.0, R, &mut psi);
        let mean = |x: &[f64]| {
            (0..x.len()).map(|i| grid.area(i) * x[i]).sum::<f64>() / (4.0 * std::f64::consts::PI)
        };
        let (mp, my) = (mean(&psi), mean(&y));
        let size = y.iter().map(|v| v.abs()).fold(0.0, f64::max);
        let error = psi
            .iter()
            .zip(&y)
            .map(|(p, v)| (p - mp - v + my).abs())
            .fold(0.0, f64::max);
        assert!(error < 0.02 * size, "{error} of {size}");
        solve.solve(&grid, &gradient, 1.0, R, &mut psi);
        let left = psi.iter().map(|p| p.abs()).fold(0.0, f64::max);
        assert!(left < 0.01 * size, "{left} of {size}");
    }
}
