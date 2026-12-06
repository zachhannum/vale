//! The transport of the humidity by the surface wind: a first-order upwind
//! step in flux form, so the water of the air is conserved, and the
//! divergence of the wind, which lifts the air at the top of the boundary
//! layer.

use isotherm_fields::Means;

use crate::Setup;
use crate::circulation::{east_north, last_month, partial_month};
use crate::grid::{Grid, Vector, add, dot, scale, sub};

/// The most sub-steps of the advection of a step.
pub const MAX_SUBSTEPS: usize = 64;
/// The wind speed of the sub-steps before the first month ends, in m/s.
const FIRST_WIND_M_S: f64 = 10.0;

/// The f64 buffers of the transport for each cell.
pub const F64_PER_CELL: usize = 6;

/// The rates of the transport of the humidity of a step.
pub struct Humidity {
    /// The share of the water of each cell that leaves through each edge
    /// in each second, in 1/s.
    outflow: Vec<[f64; 4]>,
    /// The divergence of the wind, in 1/s.
    divergence: Vec<f64>,
    /// The humidity before a sub-step.
    old: Vec<f64>,
    substeps: usize,
}

/// The speed of the wind `wind` through each edge of each cell, outward,
/// in m/s: the mean of the winds that the two cells reconstruct at the
/// midpoint of the edge, along the normal.
fn edge_speed(grid: &Grid, wind: &[Vector], i: usize, k: usize) -> f64 {
    dot(edge_wind(grid, wind, i, k), grid.edges(i)[k].normal)
}

/// The wind `wind` at the midpoint of edge `k` of cell `i`: the mean of the
/// winds that the two cells reconstruct there.
pub fn edge_wind(grid: &Grid, wind: &[Vector], i: usize, k: usize) -> Vector {
    let e = &grid.edges(i)[k];
    let j = e.neighbor as usize;
    let mid = add(
        at_edge(grid, wind, i, k),
        at_edge(grid, wind, j, e.back as usize),
    );
    scale(mid, 0.5)
}

/// The wind of cell `i` at the midpoint of its edge `k`, from its
/// least-squares gradient.
fn at_edge(grid: &Grid, wind: &[Vector], i: usize, k: usize) -> Vector {
    let weights = edge_weights(grid, i, k);
    let mut v = wind[i];
    for (e, w) in grid.edges(i).iter().zip(weights) {
        v = add(v, scale(sub(wind[e.neighbor as usize], wind[i]), w));
    }
    v
}

/// The weights of the differences to the four neighbors of cell `i` in the
/// value at the midpoint of its edge `k`.
pub fn edge_weights(grid: &Grid, i: usize, k: usize) -> [f64; 4] {
    let offset = grid.edges(i)[k].mid_offset;
    grid.lsq(i).map(|w| dot(offset, w))
}

/// The share of the water of cell `i` that leaves through its edge `k` in
/// each second, in 1/s, with the outward speed `speed`, in m/s: the air of
/// depth `H_t` above both cells crosses the edge.
fn outflow_rate(grid: &Grid, setup: &Setup, i: usize, k: usize, speed: f64) -> f64 {
    let p = &setup.params;
    let mass = &setup.air_mass;
    let e = &grid.edges(i)[k];
    let over = mass[i].min(mass[e.neighbor as usize]) / mass[i];
    let depth = p.transport_depth_m / p.humidity_depth_m;
    depth * over * speed.max(0.0) * e.length / (grid.area(i) * setup.radius_m)
}

/// The sub-steps that keep the largest outflow of a cell in one sub-step
/// at most all of its water, with the outward speed `speed(i, k)` of each
/// edge.
fn substeps_for(grid: &Grid, setup: &Setup, speed: impl Fn(usize, usize) -> f64) -> usize {
    let mut worst: f64 = 0.0;
    for i in 0..grid.len() {
        let sum: f64 = (0..4)
            .map(|k| outflow_rate(grid, setup, i, k, speed(i, k)))
            .sum();
        worst = worst.max(sum * setup.dt);
    }
    (worst.ceil() as usize).clamp(1, MAX_SUBSTEPS)
}

/// The wind vectors from the wind east and north of each cell.
fn vectors(grid: &Grid, east: &[f64], north: &[f64]) -> Vec<Vector> {
    (0..grid.len())
        .map(|i| {
            let (e, n) = east_north(grid.center(i));
            add(scale(e, east[i]), scale(n, north[i]))
        })
        .collect()
}

/// The sub-steps of the advection of a run that starts, or that continues
/// `means`: those of the mean wind of the last month, or before a month
/// ends, those of a wind of the same speed through each edge, out of half
/// of the edges.
pub fn substeps(grid: &Grid, setup: &Setup, means: Option<&Means>) -> usize {
    if let Some([_, east, north]) = means.and_then(last_month) {
        let wind = vectors(grid, &east, &north);
        return substeps_for(grid, setup, |i, k| edge_speed(grid, &wind, i, k));
    }
    // Out of half of the edges, at the full speed.
    substeps_for(
        grid,
        setup,
        |_, k| {
            if k % 2 == 0 { FIRST_WIND_M_S } else { 0.0 }
        },
    )
}

impl Humidity {
    /// The transport of a run that starts, or that continues `means`.
    pub fn new(grid: &Grid, setup: &Setup, means: Option<&Means>) -> Humidity {
        let n = grid.len();
        Humidity {
            outflow: vec![[0.0; 4]; n],
            divergence: vec![0.0; n],
            old: vec![0.0; n],
            substeps: substeps(grid, setup, means),
        }
    }

    fn set_substeps(&mut self, grid: &Grid, setup: &Setup, east: &[f64], north: &[f64]) {
        let wind = vectors(grid, east, north);
        self.substeps = substeps_for(grid, setup, |i, k| edge_speed(grid, &wind, i, k));
    }

    /// Sets the sub-steps from the mean wind of the month that the sums of
    /// `means` hold, if they hold all of its steps.
    pub fn month_end(&mut self, grid: &Grid, setup: &Setup, means: &Means) {
        if let Some([_, east, north]) = partial_month(means) {
            self.set_substeps(grid, setup, &east, &north);
        }
    }

    /// Sets the rates of the outflow and the divergence from the wind of
    /// the step. The outflow of a cell in a sub-step takes at most all of
    /// its water.
    pub fn prepare(&mut self, grid: &Grid, setup: &Setup, wind: &[Vector]) {
        let h = setup.dt / self.substeps as f64;
        for i in 0..grid.len() {
            let scale = 1.0 / (grid.area(i) * setup.radius_m);
            let mut divergence = 0.0;
            let mut sum = 0.0;
            for k in 0..4 {
                let length = grid.edges(i)[k].length;
                let speed = edge_speed(grid, wind, i, k);
                divergence += speed * length * scale;
                let rate = outflow_rate(grid, setup, i, k, speed);
                self.outflow[i][k] = rate;
                sum += rate;
            }
            self.divergence[i] = divergence;
            if sum * h > 1.0 {
                for r in &mut self.outflow[i] {
                    *r /= sum * h;
                }
            }
        }
    }

    /// Carries the humidity `q` with the wind of [`Humidity::prepare`] for
    /// a step of `dt` seconds. `mass` is the share of the air of sea level
    /// above each cell, which scales the column of the cell.
    pub fn advect(&mut self, grid: &Grid, mass: &[f64], dt: f64, q: &mut [f64]) {
        let h = dt / self.substeps as f64;
        for _ in 0..self.substeps {
            self.old.copy_from_slice(q);
            for (i, q) in q.iter_mut().enumerate() {
                let mut gain = 0.0;
                let mut out = 0.0;
                for (k, e) in grid.edges(i).iter().enumerate() {
                    let j = e.neighbor as usize;
                    out += self.outflow[i][k];
                    gain += self.outflow[j][e.back as usize] * self.old[j] * grid.area(j) * mass[j];
                }
                *q = self.old[i] * (1.0 - h * out) + h * gain / (grid.area(i) * mass[i]);
            }
        }
    }

    /// R13 loop: adds the upwind flux of the water vapor of `q` by `wind`
    /// at each cell to `out`, east and north, in kg/m/s, from the fluxes
    /// through its edges, and the wind east and north.
    pub fn add_flux(
        &self,
        grid: &Grid,
        setup: &Setup,
        wind: &[Vector],
        q: &[f64],
        out: &mut [[f64; 13]],
    ) {
        let p = &setup.params;
        let depth = p.transport_depth_m / p.humidity_depth_m;
        for i in 0..grid.len() {
            let (east, north) = east_north(grid.center(i));
            let mut f = [0.0; 3];
            let mut half = 0.0;
            for k in 0..4 {
                let e = &grid.edges(i)[k];
                let j = e.neighbor as usize;
                let speed = edge_speed(grid, wind, i, k);
                let over = setup.air_mass[i].min(setup.air_mass[j]);
                let up = if speed > 0.0 { i } else { j };
                let flux = depth * over * speed * setup.column_kg * q[up];
                f = add(f, scale(e.normal, flux * e.length));
                half += 0.5 * e.length;
            }
            out[i][0] += dot(f, east) / half;
            out[i][1] += dot(f, north) / half;
            out[i][4] += dot(wind[i], east);
            out[i][5] += dot(wind[i], north);
        }
    }

    /// The divergence of the wind of the step, in 1/s.
    /// R12 loop: sets only the divergence from `wind`.
    pub fn set_divergence(&mut self, grid: &Grid, setup: &Setup, wind: &[Vector]) {
        for i in 0..grid.len() {
            let scale = 1.0 / (grid.area(i) * setup.radius_m);
            let mut divergence = 0.0;
            for k in 0..4 {
                divergence += edge_speed(grid, wind, i, k) * grid.edges(i)[k].length * scale;
            }
            self.divergence[i] = divergence;
        }
    }

    pub fn divergence(&self) -> &[f64] {
        &self.divergence
    }

    /// The sub-steps of the advection of each step.
    pub fn substeps(&self) -> usize {
        self.substeps
    }

    pub fn heap_bytes(&self) -> u64 {
        ((self.outflow.capacity() * 4 + self.divergence.capacity() + self.old.capacity()) * 8)
            as u64
    }
}

#[cfg(test)]
mod tests {
    use isotherm_world::{Planet, World};

    use super::*;
    use crate::grid::{cross, normalize};
    use crate::model::Params;
    use crate::ops::QuadraticGradient;

    #[test]
    fn a_uniform_humidity_stays_uniform_under_a_tilted_solid_body_wind() {
        let world = World::flat("Ocean", Planet::earth(), 32);
        let grid = Grid::new(32);
        let setup = Setup::new(&world, &grid, Params::earth());
        // A solid-body rotation of 20 m/s at its equator, about an axis
        // that no face is symmetric about. It has no divergence.
        let axis = normalize([0.3, 0.2, 1.0]);
        let speed = 20.0;
        let wind: Vec<Vector> = (0..grid.len())
            .map(|i| scale(cross(axis, grid.center(i)), speed))
            .collect();
        let mut humidity = Humidity::new(&grid, &setup, None);
        humidity.substeps = substeps_for(&grid, &setup, |i, k| edge_speed(&grid, &wind, i, k));
        humidity.prepare(&grid, &setup, &wind);
        let rotation = speed / setup.radius_m;
        let worst = humidity
            .divergence()
            .iter()
            .fold(0.0, |a: f64, d| a.max(d.abs()));
        assert!(worst < 0.01 * rotation, "{}", worst / rotation);

        let q0 = 0.01;
        let mut q = vec![q0; grid.len()];
        let steps = (30.0 * 86_400.0 / setup.dt).round() as usize;
        for _ in 0..steps {
            humidity.advect(&grid, &setup.air_mass, setup.dt, &mut q);
        }
        let error = q.iter().fold(0.0, |a: f64, v| a.max((v / q0 - 1.0).abs()));
        assert!(error < 1e-3, "{error}");
    }

    /// A point at the angle `t` from `p` toward the unit tangent `e`.
    fn toward(p: Vector, e: Vector, t: f64) -> Vector {
        normalize(add(scale(p, t.cos()), scale(e, t.sin())))
    }

    #[test]
    fn the_divergence_of_the_gradient_wind_of_a_smooth_field_is_its_laplacian() {
        // A smooth field with no symmetry of the faces, and its surface
        // Laplacian from second differences along two great circles.
        let f = |p: Vector| p[0] * p[1] + 0.5 * p[2] * p[2] + 0.3 * p[0];
        let laplacian = |p: Vector| {
            let (e1, e2) = crate::grid::basis(p);
            let h: f64 = 1e-4;
            [e1, e2]
                .iter()
                .map(|&e| (f(toward(p, e, h)) - 2.0 * f(p) + f(toward(p, e, -h))) / (h * h))
                .sum::<f64>()
        };
        let grid = Grid::new(32);
        let q: Vec<f64> = (0..grid.len()).map(|i| f(grid.center(i))).collect();
        let mut wind = vec![[0.0; 3]; grid.len()];
        QuadraticGradient::new(&grid).apply(&q, &mut wind);
        let mut worst: f64 = 0.0;
        for i in 0..grid.len() {
            let divergence: f64 = (0..4)
                .map(|k| edge_speed(&grid, &wind, i, k) * grid.edges(i)[k].length / grid.area(i))
                .sum();
            worst = worst.max((divergence - laplacian(grid.center(i))).abs());
        }
        // The Laplacian is up to about 3 in size.
        assert!(worst < 0.03, "{worst}");
    }
}
