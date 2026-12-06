//! The surface wind and the sea-level pressure of tier 2. The zonal mean
//! comes from the two-layer model of [`crate::zonal`]. The part that varies
//! with longitude comes from a damped, steady mode of the lower layer on a
//! coarse grid (Gill 1980; Lindzen and Nigam 1987), which a spline carries to
//! the grid of the model. `docs/isotherm/SCIENCE.md` gives the equations.

#![allow(clippy::needless_range_loop)]

use crate::advection::{self, Corners, Streamfunction};
use crate::circulation::east_north;
use crate::grid::{FACES, Grid, Vector, add, cross, scale, sub};
use crate::ops::{QuadraticGradient, Stencil, tangent_part};
use crate::setup::Setup;
use crate::solver::{self, Solver};
use crate::spline::SplineTable;
use crate::zonal::{
    BANDS, Closure, Planet, STATE_LEN, Zonal, ZonalForcing, ZonalOutput, interface_offset,
};

/// The largest face size of the grid of the damped mode.
pub const DYNAMICS_SIZE: usize = 32;
/// The residual of the solve of the damped mode, relative to its right side,
/// and the largest number of iterations.
pub const TOLERANCE: f64 = 1e-6;
pub const MAX_ITERATIONS: usize = 1000;

/// The days of the spin-up of the zonal model.
const SPIN_UP_DAYS: f64 = 60.0;
/// Whether the precipitation of the step before heats the damped mode. It
/// does not.
pub const PRECIP_HEATING: bool = false;
/// The share of the east wind of the lower layer that the wind at 10 m has
/// over the sea. The log wind law `u(z) ∝ ln(z / z₀)` (Stull 1988) gives
/// `ln(10 / z₀) / ln(h / z₀)`, which is 0.8 for the roughness length
/// z₀ = 0.2 mm of the sea and the top h = 150 m of the surface layer.
pub const SURFACE_FACTOR: f64 = 0.8;
/// The share of the east wind of the lower layer that the wind at 10 m has
/// over land: the same law with the roughness length z₀ = 0.1 m of
/// farmland (Stull 1988, table of roughness lengths) gives 0.63. The law
/// takes the same wind at h over land and sea, so 0.63 is an upper bound.
pub const SURFACE_FACTOR_LAND: f64 = 0.63;

/// The share of the east wind of the lower layer that the wind at 10 m has
/// over land or over the sea.
pub fn surface_factor(land: bool) -> f64 {
    if land {
        SURFACE_FACTOR_LAND
    } else {
        SURFACE_FACTOR
    }
}
/// The time scale of the damping of the interface of the damped mode on the
/// Earth, in s.
const DAMPING_S: f64 = 3.0 * 86_400.0;
/// The friction of the wind of the damped mode over the sea, in 1/s, the
/// factor of land, and the damping of its upper layer.
const FRICTION_SEA: f64 = 1.0 / (2.0 * 86_400.0);
const FRICTION_LAND_FACTOR: f64 = 2.0;
const FRICTION_UP: f64 = 1.0 / (40.0 * 86_400.0);
const P0_PA: f64 = 101_325.0;

/// The face size of the grid of the damped mode for a model of face size
/// `n`: the largest divisor of `n` up to [`DYNAMICS_SIZE`].
pub fn dynamics_size(n: usize) -> usize {
    (1..=DYNAMICS_SIZE.min(n))
        .rev()
        .find(|d| n.is_multiple_of(*d))
        .unwrap_or(1)
}

/// The tables of the spline from the damped mode to the model grid.
pub struct SplineTables<'a> {
    /// The width of the table of cells of a face.
    pub width: usize,
    /// The cells of all faces.
    pub cells: &'a [u32],
    /// The first cell and the weights of each column or row of a face.
    pub axis: &'a [(i32, [f32; 4])],
}

/// The weights of the hat functions of the bands of latitude at each cell of
/// a grid. A cell lies between the centers of two bands.
pub struct Bands {
    count: usize,
    first: Vec<u16>,
    /// The weight of the second band.
    second: Vec<f32>,
}

impl Bands {
    /// The [`BANDS`] bands of 2° at each cell of `grid`.
    pub fn new(grid: &Grid) -> Bands {
        Bands::with_count(grid, BANDS)
    }

    /// `count` bands of equal width at each cell of `grid`.
    pub fn with_count(grid: &Grid, count: usize) -> Bands {
        let step = std::f64::consts::PI / count as f64;
        let (mut first, mut second) = (
            Vec::with_capacity(grid.len()),
            Vec::with_capacity(grid.len()),
        );
        for i in 0..grid.len() {
            let lat = grid.lat_lon(i).0;
            let t = (lat + std::f64::consts::FRAC_PI_2) / step - 0.5;
            let k0 = t.floor().clamp(0.0, (count - 2) as f64);
            first.push(k0 as u16);
            second.push((t - k0).clamp(0.0, 1.0) as f32);
        }
        Bands {
            count,
            first,
            second,
        }
    }

    /// The two bands of cell `i` and their weights.
    fn at(&self, i: usize) -> (usize, f64, f64) {
        let w1 = f64::from(self.second[i]);
        (usize::from(self.first[i]), 1.0 - w1, w1)
    }

    /// The value at cell `i` of a function of the bands, linear in
    /// latitude.
    pub fn value(&self, i: usize, bands: &[f64]) -> f64 {
        let (k, w0, w1) = self.at(i);
        w0 * bands[k] + w1 * bands[k + 1]
    }

    pub fn heap_bytes(&self) -> u64 {
        (self.first.capacity() * 2 + self.second.capacity() * 4) as u64
    }

    /// The face-grid tables of the bands: the first band of each cell and
    /// the weight of the second.
    pub fn tables(&self) -> (&[u16], &[f32]) {
        (&self.first, &self.second)
    }

    /// The sums of the weights of each band, with the area of each cell.
    pub fn weights(&self, areas: &[f64]) -> Vec<f64> {
        let mut sums = vec![0.0; self.count];
        for (i, &a) in areas.iter().enumerate() {
            let (k, w0, w1) = self.at(i);
            sums[k] += a * w0;
            sums[k + 1] += a * w1;
        }
        sums
    }

    /// The mean of `x` in each band, weighted by the hat of the band and by
    /// area, with 0 in a band with no cells.
    pub fn raw_means(&self, areas: &[f64], x: &[f64]) -> Vec<f64> {
        let mut sums = vec![0.0; self.count];
        for (i, &a) in areas.iter().enumerate() {
            let (k, w0, w1) = self.at(i);
            sums[k] += a * w0 * x[i];
            sums[k + 1] += a * w1 * x[i];
        }
        let weights = self.weights(areas);
        (0..self.count)
            .map(|k| {
                if weights[k] > 0.0 {
                    sums[k] / weights[k]
                } else {
                    0.0
                }
            })
            .collect()
    }

    /// The sums of `x` in each of the [`BANDS`] bands, weighted by the hat
    /// of the band and by area.
    pub fn sums(&self, areas: &[f64], x: &[f64]) -> [f64; BANDS] {
        assert_eq!(self.count, BANDS);
        let mut sums = [0.0; BANDS];
        for (i, &a) in areas.iter().enumerate() {
            let (k, w0, w1) = self.at(i);
            sums[k] += a * w0 * x[i];
            sums[k + 1] += a * w1 * x[i];
        }
        sums
    }

    /// The mean of `x` in each of the [`BANDS`] bands, weighted by the hat of
    /// the band and by area. A band with no cells takes the line between the
    /// nearest bands that have cells. One pass of the 1-2-1 filter follows.
    pub fn means(&self, areas: &[f64], x: &[f64]) -> [f64; BANDS] {
        Bands::finish(&self.weights(areas), &self.sums(areas, x))
    }

    /// The means of the bands from their `sums` and their `weights`, as in
    /// [`Bands::means`].
    pub fn finish(weights: &[f64], sums: &[f64]) -> [f64; BANDS] {
        let limit = 1e-9 * weights.iter().cloned().fold(0.0, f64::max);
        let known: [Option<f64>; BANDS] =
            std::array::from_fn(|k| (weights[k] > limit).then(|| sums[k] / weights[k]));
        let mut out: [f64; BANDS] = std::array::from_fn(|k| {
            known[k].unwrap_or_else(|| {
                let below = (0..k).rev().find_map(|j| known[j].map(|v| (j, v)));
                let above = (k + 1..BANDS).find_map(|j| known[j].map(|v| (j, v)));
                match (below, above) {
                    (Some((j, a)), Some((l, b))) => a + (b - a) * (k - j) as f64 / (l - j) as f64,
                    (Some((_, v)), None) | (None, Some((_, v))) => v,
                    (None, None) => 0.0,
                }
            })
        });
        let z = out;
        for k in 0..BANDS {
            out[k] = 0.25 * z[k.saturating_sub(1)] + 0.5 * z[k] + 0.25 * z[(k + 1).min(BANDS - 1)];
        }
        out
    }
}

/// The removal of the zonal mean from a field: the least-squares fit of the
/// field by the hats of the bands, subtracted from it. The bands of the
/// result then have the mean 0.
pub struct Projection {
    diagonal: Vec<f64>,
    off: Vec<f64>,
    valid: Vec<bool>,
}

impl Projection {
    pub(crate) fn new(bands: &Bands, areas: &[f64]) -> Projection {
        let count = bands.count;
        let mut diagonal = vec![0.0; count];
        let mut off = vec![0.0; count - 1];
        for (i, &a) in areas.iter().enumerate() {
            let (k, w0, w1) = bands.at(i);
            diagonal[k] += a * w0 * w0;
            diagonal[k + 1] += a * w1 * w1;
            off[k] += a * w0 * w1;
        }
        let weights = bands.weights(areas);
        let limit = 1e-9 * weights.iter().cloned().fold(0.0, f64::max);
        let valid: Vec<bool> = weights.iter().map(|&w| w > limit).collect();
        for k in 0..count {
            if !valid[k] {
                diagonal[k] = 1.0;
                if k > 0 {
                    off[k - 1] = 0.0;
                }
                if k < count - 1 {
                    off[k] = 0.0;
                }
            }
        }
        Projection {
            diagonal,
            off,
            valid,
        }
    }

    /// The diagonal and the off-diagonal of the normal equations of the
    /// fit, and whether each band holds cells. The right side of a band
    /// that holds no cells is 0.
    pub fn tables(&self) -> (&[f64], &[f64], &[bool]) {
        (&self.diagonal, &self.off, &self.valid)
    }

    /// Subtracts the fit from `x`.
    pub(crate) fn remove(&self, bands: &Bands, areas: &[f64], x: &mut [f64]) {
        let count = bands.count;
        let mut rhs = vec![0.0; count];
        for (i, &a) in areas.iter().enumerate() {
            let (k, w0, w1) = bands.at(i);
            rhs[k] += a * w0 * x[i];
            rhs[k + 1] += a * w1 * x[i];
        }
        for k in 0..count {
            if !self.valid[k] {
                rhs[k] = 0.0;
            }
        }
        // The Thomas algorithm for the tridiagonal system.
        let mut c = vec![0.0; count];
        let mut d = vec![0.0; count];
        let mut m = self.diagonal[0];
        c[0] = self.off[0] / m;
        d[0] = rhs[0] / m;
        for k in 1..count {
            m = self.diagonal[k] - self.off[k - 1] * c[k - 1];
            if k < count - 1 {
                c[k] = self.off[k] / m;
            }
            d[k] = (rhs[k] - self.off[k - 1] * d[k - 1]) / m;
        }
        let mut fit = vec![0.0; count];
        fit[count - 1] = d[count - 1];
        for k in (0..count - 1).rev() {
            fit[k] = d[k] - c[k] * fit[k + 1];
        }
        for (i, x) in x.iter_mut().enumerate() {
            *x -= bands.value(i, &fit);
        }
    }
}

/// The land share of each grid of the solver, the shares of the fine grid
/// restricted to the coarse ones.
fn land_levels(grid: &Grid, land: &[f64]) -> Vec<(usize, Vec<f64>)> {
    let mut levels = vec![(grid.n(), land.to_vec())];
    let sizes = solver::face_sizes(grid.n());
    let mut fine = Grid::new(grid.n());
    for &n in &sizes[1..] {
        let coarse = Grid::new(n);
        let mut values = vec![0.0; coarse.len()];
        solver::restrict(
            &fine,
            &coarse,
            &levels.last().expect("a level").1,
            &mut values,
        );
        levels.push((n, values));
        fine = coarse;
    }
    levels
}

/// The surface wind and the sea-level pressure of each cell.
pub struct Air {
    /// R5 loop: the cells of the damped mode in rows of latitude, by
    /// longitude.
    rows: Vec<Vec<usize>>,
    /// R5 loop: the latent heating that forces the damped mode, in K.
    mode_heat: Vec<f64>,
    ratio: usize,
    grid_d: Grid,
    zonal: Zonal,
    solver: Solver,
    bands: Bands,
    bands_d: Bands,
    projection: Projection,
    spline: Option<SplineTable>,
    /// The land share of each band, and of each cell of the damped mode
    /// after one pass of smoothing.
    land_bands: [f64; BANDS],
    land_d: Vec<f64>,
    /// The friction of each cell of the damped mode, in 1/s.
    friction: Vec<f64>,
    /// The Coriolis parameter of each cell of the damped mode, in 1/s.
    coriolis: Vec<f64>,
    /// The area of the model cells of each cell of the damped mode.
    block_area: Vec<f64>,
    /// The sums of the weights of each band over the model cells, and the
    /// sums of the sea-level temperature.
    band_weights: Vec<f64>,
    band_sums: [f64; BANDS],
    /// The interface of the damped mode, in m.
    eta: Vec<f64>,
    temperature_d: Vec<f64>,
    /// R3 loop: the weight of a warm anomaly of each cell of the damped
    /// mode, the depth of its mixed layer over a reference depth.
    weight_d: Vec<f64>,
    cold_d: Vec<f64>,
    /// R3 loop: the heat of each model cell that forces only the zonal
    /// model, as an equivalent temperature in K.
    zonal_heat: Vec<f64>,
    rhs: Vec<f64>,
    diag: Vec<f64>,
    ones: Vec<f64>,
    wind_d: Vec<Vector>,
    pressure_d: Vec<f64>,
    gradients: Vec<Vector>,
    /// The gradient of the damped mode.
    gradient: QuadraticGradient,
    wind: Vec<Vector>,
    vapor_wind: Vec<Vector>,
    /// R13 loop: the east wind of the upper and the lower layer at each cell.
    layer_u: Vec<[f64; 2]>,
    pressure: Vec<f64>,
    /// The solve of the streamfunction on the grid of the damped mode.
    poisson: Streamfunction,
    /// The streamfunction of the rotational part of the wind of the lower
    /// layer of the damped mode, in m²/s.
    psi_d: Vec<f64>,
    /// The streamfunction of the zonal wind of the lower layer at the center
    /// of each band, in m²/s.
    psi_z: [f64; BANDS],
    /// The streamfunction of the lower layer at each cell, in m²/s.
    psi: Vec<f64>,
    /// The corners of the grid of the damped mode, and the streamfunction
    /// of the lower layer at its cells, for the sub-steps of the transport
    /// of heat.
    corners_d: Corners,
    psi_coarse: Vec<f64>,
    planet: Planet,
    warm: bool,
    iterations: usize,
    residual: f64,
}

impl Air {
    pub fn new(grid: &Grid, setup: &Setup) -> Air {
        let n = grid.n();
        let n_d = dynamics_size(n);
        let ratio = n / n_d;
        let grid_d = Grid::new(n_d);
        let pressure_ratio = setup.atmosphere.surface_pressure_pa / P0_PA;
        let planet = Planet {
            radius_m: setup.radius_m,
            omega: setup.omega,
            gravity: setup.gravity,
            surface_pressure_pa: setup.atmosphere.surface_pressure_pa,
            gas_constant: setup.params.gas_constant,
            cp: setup.params.cp,
            lapse: setup.lapse,
            reference_temperature_k: setup.params.standard_temperature_k,
            eddy_diffusivity: [setup.params.d0; 2],
            closure: Closure {
                eddy_factor: setup.params.eddy_factor,
                smooth_width: setup.params.smooth_width,
                break_distance: setup.params.break_distance,
            },
        };
        let zonal = Zonal::new(&planet);
        let bands = Bands::new(grid);
        let band_weights = bands.weights(grid.areas());
        let bands_d = Bands::with_count(&grid_d, BANDS.min(2 * n_d));
        let projection = Projection::new(&bands_d, grid_d.areas());
        let land_m: Vec<f64> = setup.land.iter().map(|&l| f64::from(u8::from(l))).collect();
        let land_bands = bands.means(grid.areas(), &land_m);
        // The share of land of each cell of the damped mode, and the area
        // of the model cells in it.
        let cell_of = |i: usize| {
            let (face, x, y) = grid.face_xy(i);
            grid_d.index(face, x / ratio, y / ratio)
        };
        let mut land_d = vec![0.0; grid_d.len()];
        let mut block_area = vec![0.0; grid_d.len()];
        for i in 0..grid.len() {
            land_d[cell_of(i)] += grid.area(i) * land_m[i];
            block_area[cell_of(i)] += grid.area(i);
        }
        for (l, a) in land_d.iter_mut().zip(&block_area) {
            *l /= a;
        }
        let share: Vec<f64> = (0..grid_d.len())
            .map(|i| {
                let around: f64 = grid_d
                    .edges(i)
                    .iter()
                    .map(|e| land_d[e.neighbor as usize])
                    .sum();
                0.5 * land_d[i] + 0.125 * around
            })
            .collect();
        // As in the zonal model, the drag does not depend on `p_s`.
        // R3 loop: ISOTHERM_FRIC and ISOTHERM_FRIC_LAND scale the friction
        // of the sea and the factor of land.
        let envf = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f64>().ok());
        let friction_sea = FRICTION_SEA * envf("ISOTHERM_FRIC").unwrap_or(1.0);
        let land_factor = envf("ISOTHERM_FRIC_LAND").unwrap_or(FRICTION_LAND_FACTOR);
        let friction: Vec<f64> = share
            .iter()
            .map(|l| friction_sea * (1.0 + (land_factor - 1.0) * l))
            .collect();
        let up = FRICTION_UP;
        let omega = planet.omega;
        let radius = planet.radius_m;
        let levels = land_levels(&grid_d, &share);
        // The coefficients of the flux operator, without the speed of the
        // waves, from the friction and the rotation of each grid.
        let solver = Solver::with_operator(&grid_d, |g| {
            let land = &levels.iter().find(|l| l.0 == g.n()).expect("a level").1;
            let (a, b): (Vec<f64>, Vec<f64>) = (0..g.len())
                .map(|i| {
                    let eps = 0.5 * (friction_sea * (1.0 + (land_factor - 1.0) * land[i]) + up);
                    let f = 2.0 * omega * g.center(i)[2];
                    let d = eps * eps + f * f;
                    (-eps / d, -f / d)
                })
                .unzip();
            Stencil::damped(g, &a, &b, radius)
        });
        let coriolis = (0..grid_d.len())
            .map(|i| 2.0 * omega * grid_d.center(i)[2])
            .collect();
        let spline = (n > n_d).then(|| SplineTable::new(&grid_d, n));
        let cells = grid_d.len();
        let damping = DAMPING_S * pressure_ratio;
        let rows = {
            let count = 2 * grid_d.n();
            let mut rows = vec![Vec::new(); count];
            for i in 0..grid_d.len() {
                let lat = grid_d.lat_lon(i).0;
                let k = (((lat / std::f64::consts::PI) + 0.5) * count as f64) as usize;
                rows[k.min(count - 1)].push(i);
            }
            for r in &mut rows {
                r.sort_by(|&a, &b| grid_d.lat_lon(a).1.total_cmp(&grid_d.lat_lon(b).1));
            }
            rows
        };
        Air {
            mode_heat: Vec::new(),
            rows,
            ratio,
            zonal,
            solver,
            bands,
            bands_d,
            projection,
            spline,
            land_bands,
            land_d: share,
            friction,
            coriolis,
            block_area,
            band_weights,
            band_sums: [0.0; BANDS],
            eta: vec![0.0; cells],
            temperature_d: vec![0.0; cells],
            weight_d: vec![1.0; cells],
            cold_d: vec![1.0; cells],
            zonal_heat: Vec::new(),
            rhs: vec![0.0; cells],
            diag: vec![1.0 / damping; cells],
            ones: vec![1.0; cells],
            wind_d: vec![[0.0; 3]; cells],
            pressure_d: vec![0.0; cells],
            gradients: vec![[0.0; 3]; cells],
            gradient: QuadraticGradient::new(&grid_d),
            wind: vec![[0.0; 3]; grid.len()],
            vapor_wind: vec![[0.0; 3]; grid.len()],
            layer_u: vec![[0.0; 2]; grid.len()],
            pressure: vec![planet.surface_pressure_pa; grid.len()],
            poisson: Streamfunction::new(&grid_d, planet.radius_m),
            psi_d: vec![0.0; cells],
            psi_z: [0.0; BANDS],
            psi: vec![0.0; grid.len()],
            corners_d: Corners::new(&grid_d),
            psi_coarse: vec![0.0; cells],
            grid_d,
            planet,
            warm: false,
            iterations: 0,
            residual: 0.0,
        }
    }

    /// Reduces the sea-level temperature `t_sl`, in K, to the inputs of the
    /// air: the sums of the bands and the mean of each cell of the damped
    /// mode.
    fn reduce(&mut self, grid: &Grid, t_sl: &[f64]) {
        self.band_sums = if self.zonal_heat.is_empty() {
            self.bands.sums(grid.areas(), t_sl)
        } else {
            let t: Vec<f64> = t_sl
                .iter()
                .zip(&self.zonal_heat)
                .map(|(a, b)| a + b)
                .collect();
            self.bands.sums(grid.areas(), &t)
        };
        self.temperature_d.fill(0.0);
        let ratio = self.ratio;
        for i in 0..grid.len() {
            let (face, x, y) = grid.face_xy(i);
            let d = self.grid_d.index(face, x / ratio, y / ratio);
            let heat = self.mode_heat.get(i).copied().unwrap_or(0.0);
            self.temperature_d[d] += grid.area(i) * (t_sl[i] + heat);
        }
        for (t, a) in self.temperature_d.iter_mut().zip(&self.block_area) {
            *t /= a;
        }
    }

    /// R5 loop: sets the equivalent temperature of the latent heating of
    /// each model cell, in K, that forces only the damped mode.
    pub fn set_mode_heat(&mut self, heat_k: &[f64]) {
        self.mode_heat.clear();
        self.mode_heat.extend_from_slice(heat_k);
    }

    /// R3 loop: sets the heat of each model cell that forces only the zonal
    /// model.
    pub fn set_zonal_heat(&mut self, heat_k: &[f64]) {
        self.zonal_heat.clear();
        self.zonal_heat.extend_from_slice(heat_k);
    }

    /// R3 loop: sets the weights of a warm and a cold anomaly of each model
    /// cell.
    pub fn set_weight(&mut self, grid: &Grid, warm: &[f64], cold: &[f64]) {
        self.weight_d.fill(0.0);
        self.cold_d.fill(0.0);
        let ratio = self.ratio;
        for i in 0..grid.len() {
            let (face, x, y) = grid.face_xy(i);
            let d = self.grid_d.index(face, x / ratio, y / ratio);
            self.weight_d[d] += grid.area(i) * warm[i];
            self.cold_d[d] += grid.area(i) * cold[i];
        }
        for ((w, c), a) in self
            .weight_d
            .iter_mut()
            .zip(&mut self.cold_d)
            .zip(&self.block_area)
        {
            *w /= a;
            *c /= a;
        }
    }

    /// Sets the reduced inputs of the next step: the sums of the bands of
    /// the sea-level temperature, weighted as in [`Bands::sums`], and its
    /// mean in each cell of the damped mode.
    pub fn set_reduced(&mut self, band_sums: &[f64], block_means: &[f64]) {
        self.band_sums.copy_from_slice(band_sums);
        self.temperature_d.copy_from_slice(block_means);
    }

    /// The sums of the weights of the bands over the model cells.
    pub fn band_weights(&self) -> &[f64] {
        &self.band_weights
    }

    /// The tables of the bands at each model cell, as in [`Bands::tables`].
    pub fn band_tables(&self) -> (&[u16], &[f32]) {
        self.bands.tables()
    }

    /// The tables of the spline from the damped mode to the model grid.
    /// `None` if the two grids are the same.
    pub fn spline_tables(&self) -> Option<SplineTables<'_>> {
        let t = self.spline.as_ref()?;
        Some(SplineTables {
            width: t.width(),
            cells: t.cells(),
            axis: t.axes(),
        })
    }

    /// The face size of the model, divided by that of the damped mode.
    pub fn ratio(&self) -> usize {
        self.ratio
    }

    /// Runs the zonal model for the temperature `t_sl`, in K at sea level,
    /// from a rest state, and solves the damped mode from zero.
    pub fn spin_up(&mut self, grid: &Grid, setup: &Setup, t_sl: &[f64]) {
        self.reduce(grid, t_sl);
        self.spin_up_reduced();
        self.combine(grid, setup);
    }

    /// [`Air::spin_up`] from the inputs of [`Air::set_reduced`].
    pub fn spin_up_reduced(&mut self) {
        let t = Bands::finish(&self.band_weights, &self.band_sums);
        let land = self.land_bands;
        self.zonal.spin_up(
            &ZonalForcing {
                temperature_k: &t,
                land: &land,
            },
            SPIN_UP_DAYS,
        );
        self.eta.fill(0.0);
        self.mode();
    }

    /// Advances the zonal model by one step, solves the damped mode for the
    /// temperature `t_sl`, and sets the wind and the pressure of each cell.
    pub fn step(&mut self, grid: &Grid, setup: &Setup, t_sl: &[f64]) {
        self.reduce(grid, t_sl);
        self.advance(setup.dt);
        self.combine(grid, setup);
    }

    /// Advances the zonal model by `dt` and solves the damped mode for the
    /// inputs of [`Air::set_reduced`]. The wind and the pressure of the
    /// damped mode and the zonal outputs are then current.
    pub fn advance(&mut self, dt: f64) {
        let t = Bands::finish(&self.band_weights, &self.band_sums);
        let land = self.land_bands;
        self.zonal.step(
            &ZonalForcing {
                temperature_k: &t,
                land: &land,
            },
            dt,
        );
        self.mode();
    }

    /// Solves the damped mode for the temperature of its cells, and sets its
    /// wind and pressure on its grid.
    fn mode(&mut self) {
        let sensitivity = self.zonal.sensitivity();
        let g_prime = self.zonal.reduced_gravity();
        let depth = self.zonal.depth_m();
        // The temperature of each cell of the damped mode, less its zonal
        // mean.
        self.projection
            .remove(&self.bands_d, self.grid_d.areas(), &mut self.temperature_d);
        if self.weight_d.iter().chain(&self.cold_d).any(|&w| w != 1.0) {
            for ((t, w), c) in self
                .temperature_d
                .iter_mut()
                .zip(&self.weight_d)
                .zip(&self.cold_d)
            {
                *t *= if *t > 0.0 { *w } else { *c };
            }
            self.projection
                .remove(&self.bands_d, self.grid_d.areas(), &mut self.temperature_d);
        }
        let damping_rate = self.diag[0];
        // R5 loop: ISOTHERM_ADV=k carries the forcing downstream with the
        // zonal wind k u2 of the lower layer over the damping time τ of the
        // interface: the steady solution of (1/τ + u ∂x) T' = T/τ along
        // each row of latitude, an exponential tail of length L = k u2 τ
        // (Held 1983, Sect. 6.5: shallow extratropical heating balanced by
        // the advection of the mean flow).
        if let Some(k) = std::env::var("ISOTHERM_ADV")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
        {
            let tau = 1.0 / damping_rate;
            let radius = self.planet.radius_m;
            let u2 = self.zonal.output().u2;
            let u1 = self.zonal.output().u1;
            let mean = std::env::var("ISOTHERM_ADV_MEAN").is_ok_and(|v| v == "1");
            // R5 loop: ISOTHERM_ADV_WARM=1 carries only the warm part, and
            // the cold domes stay in place.
            let warm_only = std::env::var("ISOTHERM_ADV_WARM").is_ok_and(|v| v == "1");
            let mut out = self.temperature_d.clone();
            for row in &self.rows {
                if row.len() < 3 {
                    continue;
                }
                let lat =
                    row.iter().map(|&i| self.grid_d.lat_lon(i).0).sum::<f64>() / row.len() as f64;
                // The wind of the zonal band at `lat`, by linear interpolation.
                let x = ((lat / std::f64::consts::PI + 0.5) * BANDS as f64 - 0.5)
                    .clamp(0.0, (BANDS - 1) as f64);
                let (b0, w) = (x.floor() as usize, x - x.floor());
                let b1 = (b0 + 1).min(BANDS - 1);
                let at = |v: &[f64; BANDS]| v[b0] * (1.0 - w) + v[b1] * w;
                let u = if mean {
                    0.5 * (at(&u1) + at(&u2))
                } else {
                    at(&u2)
                };
                let circle = 2.0 * std::f64::consts::PI * radius * lat.cos();
                let l = k * u.abs() * tau;
                if l < 1e-3 * circle {
                    continue;
                }
                let lons: Vec<f64> = row.iter().map(|&i| self.grid_d.lat_lon(i).1).collect();
                for (a, &i) in row.iter().enumerate() {
                    let (mut sum, mut wsum) = (0.0, 0.0);
                    for (b, &j) in row.iter().enumerate() {
                        // The distance downstream from j to i.
                        let mut d = (lons[a] - lons[b]) * u.signum();
                        d = d.rem_euclid(2.0 * std::f64::consts::PI) / (2.0 * std::f64::consts::PI)
                            * circle;
                        let w = (-d / l).exp() * self.grid_d.area(j);
                        let t = self.temperature_d[j];
                        sum += w * if warm_only { t.max(0.0) } else { t };
                        wsum += w;
                    }
                    out[i] = sum / wsum
                        + if warm_only {
                            self.temperature_d[i].min(0.0)
                        } else {
                            0.0
                        };
                }
            }
            self.temperature_d = out;
            self.projection
                .remove(&self.bands_d, self.grid_d.areas(), &mut self.temperature_d);
        }
        // The interface that the temperature asks for stays between the
        // ground and the lid.
        for (b, t) in self.rhs.iter_mut().zip(&self.temperature_d) {
            *b = damping_rate * interface_offset(-sensitivity * t, depth);
        }
        let speed2 = g_prime * depth / 4.0;
        (self.residual, self.iterations) = self.solver.solve_gmres(
            &self.grid_d,
            &self.diag,
            speed2,
            &self.ones,
            &self.rhs,
            &mut self.eta,
            TOLERANCE,
            MAX_ITERATIONS,
        );
        self.warm = true;
        self.projection
            .remove(&self.bands_d, self.grid_d.areas(), &mut self.eta);
        // The wind of the lower layer and the pressure.
        let (radius, up) = (self.planet.radius_m, FRICTION_UP);
        let density = self.zonal.density();
        // R5 loop: ISOTHERM_TP=H sets the pressure from the hydrostatic
        // thermal response p* = -(g p0 H / (2 R T0²)) T* of CLIMBER-2
        // (Petoukhov et al. 2000, after Blinova 1958) and CLIMBER-X
        // (Willeit et al. 2022, Eq. A37, H0 = 10 km). ISOTHERM_TP_GAMMA=Γ
        // bounds H by the depth of the heated layer, T* / (Γd - Γ) with
        // Γd = g / cp, in K/m. ISOTHERM_TP_WIND=1 also takes the wind from
        // that pressure.
        let envf = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f64>().ok());
        let tp = envf("ISOTHERM_TP");
        if let Some(h0) = tp {
            let pl = &self.planet;
            let t0 = pl.reference_temperature_k;
            let k = pl.gravity * pl.surface_pressure_pa / (2.0 * pl.gas_constant * t0 * t0);
            let gamma = envf("ISOTHERM_TP_GAMMA");
            let dry = pl.gravity / pl.cp;
            for i in 0..self.grid_d.len() {
                let t = self.temperature_d[i];
                let h = match gamma {
                    Some(g) => (t.abs() / (dry - g).max(1e-4)).min(h0),
                    None => h0,
                };
                self.pressure_d[i] = -k * h * t;
            }
            self.projection
                .remove(&self.bands_d, self.grid_d.areas(), &mut self.pressure_d);
            if envf("ISOTHERM_TP_WIND") == Some(1.0) {
                for i in 0..self.grid_d.len() {
                    self.eta[i] = self.pressure_d[i] / (0.5 * density * g_prime);
                }
            }
        }
        self.gradient.apply(&self.eta, &mut self.gradients);
        for i in 0..self.grid_d.len() {
            let c = self.grid_d.center(i);
            let g = scale(tangent_part(self.gradients[i], c), 1.0 / radius);
            let eps = 0.5 * (self.friction[i] + up);
            let f = self.coriolis[i];
            let d = eps * eps + f * f;
            let u = sub(scale(g, eps), scale(cross(c, g), f));
            self.wind_d[i] = scale(u, -g_prime / d * SURFACE_FACTOR * 0.5);
            // Under a rigid lid with no flow of the whole column, the
            // pressure at the ground changes by ρ g′ η h₁ / H = ρ g′ η / 2.
            if tp.is_none() {
                self.pressure_d[i] = 0.5 * density * g_prime * self.eta[i];
            }
        }
        self.streamfunction();
    }

    /// Sets the streamfunction of the rotational part of the wind of the
    /// lower layer: `∇²ψ_d = ζ` for the damped mode, and
    /// `ψ_z = −R ∫ u₂ dφ` for the zonal wind.
    fn streamfunction(&mut self) {
        let radius = self.planet.radius_m;
        self.poisson.solve(
            &self.grid_d,
            &self.wind_d,
            1.0 / SURFACE_FACTOR,
            radius,
            &mut self.psi_d,
        );
        // The trapezoid rule from the south pole, where the wind is 0.
        let u2 = &self.zonal.output().u2;
        let step = std::f64::consts::PI / BANDS as f64;
        let mut psi = -radius * 0.5 * u2[0] * 0.5 * step;
        for k in 0..BANDS {
            if k > 0 {
                psi -= radius * 0.5 * (u2[k - 1] + u2[k]) * step;
            }
            self.psi_z[k] = psi;
        }
    }

    /// Sets the wind and the pressure of each cell from the zonal outputs and
    /// the damped mode.
    fn combine(&mut self, grid: &Grid, setup: &Setup) {
        let zonal = self.zonal.output();
        let ps = setup.atmosphere.surface_pressure_pa;
        for i in 0..grid.len() {
            let c = grid.center(i);
            let (wind_d, pressure_d, psi_d) = match &self.spline {
                None => (self.wind_d[i], self.pressure_d[i], self.psi_d[i]),
                Some(table) => {
                    let (face, x, y) = grid.face_xy(i);
                    let mut u = [0.0; 3];
                    let mut p = 0.0;
                    let mut psi = 0.0;
                    for (cell, w) in table.corners(face, x, y) {
                        let w = f64::from(w);
                        u = add(u, scale(self.wind_d[cell], w));
                        p += w * self.pressure_d[cell];
                        psi += w * self.psi_d[cell];
                    }
                    (tangent_part(u, c), p, psi)
                }
            };
            self.psi[i] = self.bands.value(i, &self.psi_z) + psi_d;
            let (east, north) = east_north(c);
            // The north wind of the zonal model is already the wind at 10 m.
            let factor = surface_factor(setup.land[i]);
            let zonal_wind = add(
                scale(east, factor * self.bands.value(i, &zonal.u2)),
                scale(north, self.bands.value(i, &zonal.v_surface)),
            );
            self.wind[i] = add(zonal_wind, wind_d);
            // R12 loop: the wind at the height of the water vapor, the
            // lower layer without the factor of the surface layer.
            self.vapor_wind[i] = add(
                add(
                    scale(east, self.bands.value(i, &zonal.u2)),
                    scale(north, self.bands.value(i, &zonal.v_surface)),
                ),
                wind_d,
            );
            self.layer_u[i] = [
                self.bands.value(i, &zonal.u1),
                self.bands.value(i, &zonal.u2),
            ];
            self.pressure[i] = ps + self.bands.value(i, &zonal.slp_pa) + pressure_d;
        }
    }

    /// The surface wind of each cell, as a tangent vector in m/s.
    pub fn wind(&self) -> &[Vector] {
        &self.wind
    }

    /// R13 loop: the zonal-mean east wind of the upper and the lower layer at each cell.
    pub fn layer_u(&self) -> &[[f64; 2]] {
        &self.layer_u
    }

    /// R12 loop: the wind at the height of the water vapor.
    pub fn vapor_wind(&self) -> &[Vector] {
        &self.vapor_wind
    }

    /// The streamfunction of the rotational part of the wind of the lower
    /// layer at each cell, in m²/s.
    pub fn psi(&self) -> &[f64] {
        &self.psi
    }

    /// The streamfunction of the damped mode on its grid, and that of the
    /// zonal wind at the center of each band, in m²/s.
    pub fn psi_parts(&self) -> (&[f64], &[f64; BANDS]) {
        (&self.psi_d, &self.psi_z)
    }

    /// The sub-steps of the transport of heat for a step of `dt` seconds,
    /// from the streamfunction on the grid of the damped mode. A cell of
    /// the model grid is smaller by the ratio of the grids, and the flux of
    /// its edges too, so its outflow is larger by the ratio.
    pub fn heat_substeps(&mut self, dt: f64) -> usize {
        for i in 0..self.grid_d.len() {
            self.psi_coarse[i] = self.psi_d[i] + self.bands_d.value(i, &self.psi_z);
        }
        let rate = advection::largest_rate(
            &self.grid_d,
            &self.corners_d,
            &self.psi_coarse,
            self.planet.radius_m,
        );
        advection::substeps_for(rate * self.ratio as f64, dt)
    }

    /// The sea-level pressure of each cell, in Pa.
    pub fn pressure(&self) -> &[f64] {
        &self.pressure
    }

    /// True if the zonal model and the damped mode are finite.
    pub fn is_healthy(&self) -> bool {
        self.zonal.is_healthy() && self.eta.iter().all(|x| x.is_finite())
    }

    /// The density of the air at the surface of the last step, in kg/m³.
    pub fn density(&self) -> f64 {
        self.zonal.density()
    }

    /// The speed of the internal gravity wave of the two layers at the
    /// reference temperature of the planet, in m/s.
    pub fn reference_wave_speed(&self) -> f64 {
        crate::zonal::reference_wave_speed(&self.planet)
    }

    /// The outputs of the zonal model.
    pub fn zonal(&self) -> &ZonalOutput {
        self.zonal.output()
    }

    /// The interface of the damped mode on its grid, in m.
    pub fn eta(&self) -> &[f64] {
        &self.eta
    }

    /// The grid of the damped mode.
    pub fn dynamics_grid(&self) -> &Grid {
        &self.grid_d
    }

    /// The wind and the pressure of the damped mode on its grid, without
    /// the zonal mean.
    pub fn mode_fields(&self) -> (&[Vector], &[f64]) {
        (&self.wind_d, &self.pressure_d)
    }

    /// The share of land of each cell of the damped mode, after smoothing.
    pub fn land_share(&self) -> &[f64] {
        &self.land_d
    }

    /// The residual of the last solve of the damped mode, relative to its
    /// right side.
    pub fn residual(&self) -> f64 {
        self.residual
    }

    /// The number of iterations of the last solve of the damped mode.
    pub fn iterations(&self) -> usize {
        self.iterations
    }

    /// The zonal state, then the interface of the damped mode.
    pub fn state(&self) -> Vec<f64> {
        let mut state = self.zonal.state();
        state.extend_from_slice(&self.eta);
        state
    }

    /// Sets the state from [`Air::state`]. The wind and the pressure follow
    /// at the next step.
    pub fn set_state(&mut self, state: &[f64]) -> Result<(), String> {
        let cells = self.eta.len();
        if state.len() != STATE_LEN + cells {
            return Err(format!(
                "The air state has {} values, not {}.",
                state.len(),
                STATE_LEN + cells
            ));
        }
        let (zonal, eta) = state.split_at(STATE_LEN);
        if !eta.iter().all(|x| x.is_finite()) {
            return Err("The air state is not finite.".to_owned());
        }
        self.zonal.set_state(zonal)?;
        self.eta.copy_from_slice(eta);
        self.warm = true;
        Ok(())
    }

    /// The number of values of [`Air::state`] for a model of face size `n`.
    pub fn state_len(n: usize) -> usize {
        STATE_LEN + FACES * dynamics_size(n).pow(2)
    }

    pub fn heap_bytes(&self) -> u64 {
        let f64s = [
            &self.land_d,
            &self.friction,
            &self.coriolis,
            &self.block_area,
            &self.eta,
            &self.temperature_d,
            &self.rhs,
            &self.diag,
            &self.ones,
            &self.pressure_d,
            &self.pressure,
            &self.psi_d,
            &self.psi,
            &self.psi_coarse,
        ]
        .iter()
        .map(|v| v.capacity())
        .sum::<usize>();
        let vectors = self.wind_d.capacity() + self.gradients.capacity() + self.wind.capacity();
        let bands = self.bands.first.capacity() * 2
            + self.bands.second.capacity() * 4
            + self.bands_d.first.capacity() * 2
            + self.bands_d.second.capacity() * 4;
        ((f64s + 3 * vectors) * 8 + bands) as u64
            + self.grid_d.heap_bytes()
            + self.gradient.heap_bytes()
            + self.solver.heap_bytes()
            + self.poisson.heap_bytes()
            + self.corners_d.heap_bytes()
            + self.spline.as_ref().map_or(0, SplineTable::heap_bytes)
    }

    /// The heap bytes of the air of a model of face size `n`.
    pub fn bytes(n: usize) -> u64 {
        let n_d = dynamics_size(n);
        let cells_d = (FACES * n_d * n_d) as u64;
        let cells = (FACES * n * n) as u64;
        let grid = cells_d * Grid::bytes_per_cell();
        // The stencils of the damped mode have no rows of both hemispheres.
        let mixed: u64 = solver::face_sizes(n_d)
            .iter()
            .map(|&k| Stencil::mixed_bytes(k))
            .sum();
        let solver = Solver::bytes(n_d) - mixed + Streamfunction::bytes(n_d);
        // The fields of the damped mode, the wind, the pressure, and the
        // streamfunction of the model grid, and the tables of the bands.
        let f64s = 12 * cells_d + 2 * cells;
        let corners = cells_d * Corners::BYTES_PER_CELL;
        let vectors = 3 * (2 * cells_d + cells);
        let tables = 6 * (cells + cells_d);
        let spline = if n > n_d {
            SplineTable::cells_bytes(n_d) + SplineTable::axis_bytes(n)
        } else {
            0
        };
        let gradient = cells_d * QuadraticGradient::BYTES_PER_CELL;
        grid + gradient + solver + corners + (f64s + vectors) * 8 + tables + spline
    }
}
