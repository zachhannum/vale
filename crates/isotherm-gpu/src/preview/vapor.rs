//! The tables of the diffusion of the vapor of the SD model, and the shape
//! of its diffusivity in each step, as `PreviewModel::transport_humidity`
//! of `isotherm-sim` makes them. The shape and the number of sub-steps come
//! from the zonal wind of the step on the CPU, and the GPU diffuses.

use bytemuck::{Pod, Zeroable};
use isotherm_sim::grid::{add, normalize};
use isotherm_sim::preview::{VAPOR_DIFFUSIVITY, VAPOR_SHAPE_POLE_DEG};
use isotherm_sim::{Grid, Setup};

/// The bands of 5° of latitude of the shape, and its nodes.
const BANDS: usize = 36;
const NODES: usize = 37;

/// The diffusion of the vapor through each edge of a cell, as `VaporEdge`
/// in `model.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct VaporEdge {
    rate: [f32; 4],
    w: [f32; 4],
    k: [u32; 4],
}

/// The uniform of the diffusion of the vapor, as `VaporU` in `model.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct VaporUniform {
    shape: [f32; 40],
    h: f32,
    pad: [f32; 3],
}

/// The terms of the shape of the diffusivity of a cell: its band of 5°, its
/// area, `|f|` and `max(|f|, f45 / 1.6)²`, and the zonal band of the air
/// with the weight of the next band.
struct Cell {
    band: usize,
    area: f64,
    f: f64,
    cap2: f64,
    zonal: usize,
    w1: f64,
}

/// The diffusion of the vapor of a grid.
pub(super) struct Vapor {
    cells: Vec<Cell>,
    /// The rate of each edge over the shape, in 1/s, and the node of the
    /// shape at its midpoint with the weight of the next node.
    rate: Vec<[f64; 4]>,
    at: Vec<[(usize, f64); 4]>,
    sign: f64,
    exponent: f64,
    dt: f64,
}

impl Vapor {
    /// The tables of `grid`, with the zonal bands of the air of each cell,
    /// as `Air::band_tables`.
    pub(super) fn new(grid: &Grid, setup: &Setup, (first, second): (&[u16], &[f32])) -> Vapor {
        let s = setup;
        let n = grid.len();
        let f_cap = std::f64::consts::SQRT_2 * s.omega.abs() / 1.6;
        let cells = (0..n)
            .map(|i| {
                let lat = grid.lat_lon(i).0.to_degrees();
                let f = (2.0 * s.omega * lat.to_radians().sin()).abs();
                Cell {
                    band: ((lat + 90.0) / 5.0).clamp(0.0, 35.0) as usize,
                    area: grid.area(i),
                    f,
                    cap2: f.max(f_cap).powi(2),
                    zonal: usize::from(first[i]),
                    w1: f64::from(second[i]),
                }
            })
            .collect();
        let pg = s.atmosphere.surface_pressure_pa / s.gravity;
        let mut rate = vec![[0.0; 4]; n];
        let mut at = vec![[(0, 0.0); 4]; n];
        for i in 0..n {
            for (k, e) in grid.edges(i).iter().enumerate() {
                let j = e.neighbor as usize;
                let mid = normalize(add(grid.center(i), grid.center(j)));
                let lat = mid[2].clamp(-1.0, 1.0).asin().to_degrees();
                let x = ((lat + 90.0) / 5.0).clamp(0.0, 36.0);
                let node = (x.floor() as usize).min(35);
                at[i][k] = (node, x - node as f64);
                let over = s.air_mass[i].min(s.air_mass[j]) / s.air_mass[i];
                rate[i][k] = VAPOR_DIFFUSIVITY * pg / s.column_kg / (s.radius_m * s.radius_m)
                    * e.length
                    / (e.distance * grid.area(i))
                    * over;
            }
        }
        Vapor {
            cells,
            rate,
            at,
            sign: s.omega.signum(),
            exponent: s.params.eddy_exponent,
            dt: s.dt,
        }
    }

    /// The tables of the GPU.
    pub(super) fn edges(&self) -> Vec<VaporEdge> {
        self.rate
            .iter()
            .zip(&self.at)
            .map(|(r, a)| VaporEdge {
                rate: r.map(|x| x as f32),
                w: a.map(|x| x.1 as f32),
                k: a.map(|x| x.0 as u32),
            })
            .collect()
    }

    /// The shape of the diffusivity at each 5° of latitude from the zonal
    /// wind `u1` of the upper and `u2` of the lower layer of each band: the
    /// diffusivity of the mixing length `σ L²`, with the Eady growth rate
    /// `σ ~ f (u1 − u2)` and `L ~ 1 / max(|f|, f45 / 1.6)`, over its largest
    /// value in the hemisphere, to the power of the eddy exponent.
    fn shape(&self, u1: &[f64], u2: &[f64]) -> [f64; NODES] {
        let mut zt = [[0.0f64; 2]; BANDS];
        for c in &self.cells {
            let value = |u: &[f64]| (1.0 - c.w1) * u[c.zonal] + c.w1 * u[c.zonal + 1];
            let shear = ((value(u1) - value(u2)) * self.sign).max(0.0);
            zt[c.band][0] += c.area * (c.f * shear / c.cap2);
            zt[c.band][1] += c.area;
        }
        let t: Vec<f64> = zt.iter().map(|z| z[0] / z[1]).collect();
        let mut g = [0.0f64; NODES];
        for k in 1..BANDS {
            g[k] = 0.5 * (t[k] + t[k - 1]);
        }
        let mut sm = [0.0f64; NODES];
        for k in 1..BANDS {
            sm[k] = 0.25 * g[k - 1] + 0.5 * g[k] + 0.25 * g[k + 1];
        }
        let mut most = [0.0f64; 2];
        for (k, &x) in sm.iter().enumerate().take(BANDS).skip(1) {
            let lat = -90.0 + 5.0 * k as f64;
            if lat.abs() <= VAPOR_SHAPE_POLE_DEG {
                let h = usize::from(lat < 0.0);
                most[h] = most[h].max(x);
            }
        }
        std::array::from_fn(|k| {
            let lat = -90.0 + 5.0 * k as f64;
            let h = usize::from(lat < 0.0);
            if most[h] > 0.0 {
                (sm[k] / most[h]).min(1.0).powf(self.exponent)
            } else {
                0.0
            }
        })
    }

    /// The uniform of a step with the zonal wind `u1` and `u2` of the
    /// bands, and its number of sub-steps.
    pub(super) fn uniform(&self, u1: &[f64], u2: &[f64]) -> (VaporUniform, usize) {
        let shape = self.shape(u1, u2);
        let mut worst: f64 = 0.0;
        for (rate, at) in self.rate.iter().zip(&self.at) {
            let sum: f64 = (0..4)
                .map(|k| {
                    let (node, w) = at[k];
                    let g = ((1.0 - w) * shape[node] + w * shape[node + 1]).sqrt();
                    rate[k] * g * g
                })
                .sum();
            worst = worst.max(sum * self.dt);
        }
        let substeps = ((worst / 0.4).ceil() as usize).max(1);
        let mut uniform = VaporUniform {
            shape: [0.0; 40],
            h: (self.dt / substeps as f64) as f32,
            pad: [0.0; 3],
        };
        for (u, s) in uniform.shape.iter_mut().zip(shape) {
            *u = s as f32;
        }
        (uniform, substeps)
    }

    pub(super) fn heap_bytes(&self) -> u64 {
        (self.cells.capacity() * size_of::<Cell>()
            + self.rate.capacity() * 32
            + self.at.capacity() * size_of::<[(usize, f64); 4]>()) as u64
    }
}
