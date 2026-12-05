//! The drift of the sea ice with the wind. The ice moves in free drift at a
//! share of the wind at 10 m, turned to the right in the north
//! and to the left in the south. Compact ice does not converge: the ice that
//! flows into a cell fills at most the room that the cell has below the
//! largest share of ice, after the outflow that its neighbors take. The room
//! comes from passes that start with no outflow, so each
//! pass gives a room that is at most the true room, and the share of a cell
//! never goes above the largest share. An upwind step on the edges
//! of the cells moves the share of ice, its volume, the mass of its snow, and
//! the temperature of its surface. Each step is a gather over the edges of a
//! cell, so the GPU does the same in one thread per cell.

use crate::grid::{Grid, Vector};

/// The passes of the room of the cells on a grid of `face` cells on each
/// face: half a face, and at least 8. Each pass carries the room one cell
/// farther from a cell that is open, so a compact pack drifts freely over the
/// same distance on each grid.
pub fn room_passes(face: usize) -> usize {
    (face / 2).max(8)
}

/// The heat capacities and the latent heats of a sea cell, per area.
#[derive(Clone, Copy, Debug)]
pub struct Heat {
    /// The freezing point of sea water, in K.
    pub freezing_k: f64,
    /// The heat capacity of the air and of the mixed layer, in J/(m² K).
    pub air_capacity: f64,
    pub ocean_capacity: f64,
    /// The latent heat of fusion of sea ice per volume, in J/m³, and of
    /// snow per mass, in J/kg.
    pub ice_latent: f64,
    pub fusion: f64,
}

/// The ice of a sea cell after the drift: `[mean thickness, share under
/// ice, snow on the floes, temperature]`. `frozen` tells whether the cell
/// had ice before the drift.
///
/// Ice that drifts into open water takes the heat of the water above the
/// freezing point, first for the snow and then for the ice. If the heat
/// melts all of it, the water stays open. A cell that the ice leaves mixes
/// its air with the water under the ice, which is at the freezing point.
pub fn settle(frozen: bool, cell: [f64; 4], h: &Heat) -> [f64; 4] {
    let [ice, a, snow, t] = cell;
    let capacity = h.air_capacity + h.ocean_capacity;
    if ice > 0.0 && !frozen {
        let heat = capacity * (t - h.freezing_k);
        if heat <= 0.0 {
            return cell;
        }
        let mass = a * snow;
        let need = ice * h.ice_latent + mass * h.fusion;
        if heat >= need {
            return [0.0, 0.0, 0.0, h.freezing_k + (heat - need) / capacity];
        }
        let on_snow = heat.min(mass * h.fusion);
        let melt = (heat - on_snow) / h.ice_latent;
        let a1 = (a - a / (2.0 * ice) * melt).max(1e-3);
        return [
            ice - melt,
            a1,
            (mass - on_snow / h.fusion) / a1,
            h.freezing_k,
        ];
    }
    if ice <= 0.0 && frozen {
        let t1 = (h.air_capacity * t + h.ocean_capacity * h.freezing_k) / capacity;
        // A snow that is not finite stays for the check of the run.
        let snow = if snow.is_finite() { 0.0 } else { snow };
        return [0.0, 0.0, snow, t1];
    }
    cell
}

/// The smallest share under ice of a cell with ice after the drift.
pub const MIN_FRACTION: f64 = 1e-3;

/// The constants of the drift.
#[derive(Clone, Copy, Debug)]
pub struct DriftParams {
    /// The speed of the ice over the speed of the wind at 10 m.
    pub factor: f64,
    /// The angle between the drift and the wind, in radians, to the right in
    /// the north and to the left in the south.
    pub angle: f64,
    /// The largest share of a cell under ice.
    pub max_fraction: f64,
    /// The radius of the planet, in m.
    pub radius_m: f64,
}

/// The drift velocity of the ice in a cell with the unit center `r` and the
/// wind `w`, in m/s.
pub fn velocity(p: &DriftParams, r: Vector, w: Vector) -> Vector {
    // `r × w` is `w` turned by 90 degrees to the left. The turn is to the
    // right in the north.
    let phi = if r[2] >= 0.0 { -p.angle } else { p.angle };
    let (s, c) = phi.sin_cos();
    let x = [
        r[1] * w[2] - r[2] * w[1],
        r[2] * w[0] - r[0] * w[2],
        r[0] * w[1] - r[1] * w[0],
    ];
    std::array::from_fn(|k| p.factor * (c * w[k] + s * x[k]))
}

/// The buffers of the drift.
#[derive(Clone, Debug, Default)]
pub struct Drift {
    velocity: Vec<Vector>,
    /// The share of the content of each cell that may leave in the step.
    limit: Vec<f64>,
    /// The share of the inflow of each cell that it takes.
    take: Vec<f64>,
    next: Vec<f64>,
    old: Vec<[f64; 4]>,
}

/// The `f64` values of the buffers of the drift for each cell.
pub const F64_PER_CELL: usize = 10;

impl Drift {
    pub fn heap_bytes(&self) -> u64 {
        ((self.velocity.capacity() * 3
            + self.limit.capacity()
            + self.take.capacity()
            + self.next.capacity()
            + self.old.capacity() * 4)
            * 8) as u64
    }

    /// Moves the ice of one step of `dt` seconds. `ice` is the mean thickness
    /// of each cell in m, `fraction` its share under ice, `snow` the mass of
    /// snow on the floes in kg/m² with a stride of `snow_stride`, and
    /// `ground` the temperature of the surface of the floes.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        grid: &Grid,
        land: &[bool],
        wind: &[Vector],
        p: &DriftParams,
        dt: f64,
        ice: &mut [f64],
        fraction: &mut [f64],
        snow: &mut [f64],
        snow_stride: usize,
        ground: &mut [f64],
    ) {
        let n = grid.len();
        self.velocity.resize(n, [0.0; 3]);
        self.limit.resize(n, 0.0);
        self.take.resize(n, 0.0);
        self.next.resize(n, 0.0);
        self.old.resize(n, [0.0; 4]);
        for i in 0..n {
            self.velocity[i] = if land[i] {
                [0.0; 3]
            } else {
                velocity(p, grid.center(i), wind[i])
            };
            let (h, a) = if ice[i] > 0.0 {
                (ice[i], fraction[i])
            } else {
                (0.0, 0.0)
            };
            self.old[i] = [h, a, a * snow[i * snow_stride], ground[i]];
        }
        // The area of the unit sphere that crosses an edge in the step, per
        // meter of speed.
        let scale = dt / p.radius_m;
        // The cell with the smaller index gives the flux of an edge, and
        // the other cell takes it with the opposite sign, so the two sides
        // never both send.
        let moved = |s: &Self, i: usize, k: usize| -> f64 {
            let e = &grid.edges(i)[k];
            let j = e.neighbor as usize;
            if land[i] || land[j] {
                return 0.0;
            }
            let (from, edge, sign) = if i < j {
                (i, e, 1.0)
            } else {
                (j, &grid.edges(j)[e.back as usize], -1.0)
            };
            let to = edge.neighbor as usize;
            let v = &s.velocity;
            let u: f64 = (0..3)
                .map(|d| 0.5 * (v[from][d] + v[to][d]) * edge.normal[d])
                .sum();
            sign * u * edge.length * scale
        };
        // The outflow of each cell, as a share of its content, at most 1.
        for i in 0..n {
            let out: f64 = (0..4).map(|k| moved(self, i, k).max(0.0)).sum::<f64>() / grid.area(i);
            self.limit[i] = if out > 1.0 { 1.0 / out } else { 1.0 };
        }
        // The room of each cell for the ice that flows in. The first pass
        // counts none of the outflow of a cell, and each next pass counts the
        // outflow that the neighbors took in the pass before. The take only
        // grows from pass to pass, so the last take fits in the room.
        self.take.fill(0.0);
        for _ in 0..room_passes(grid.n()) {
            for i in 0..n {
                let area = grid.area(i);
                let a = self.old[i][1];
                let mut out = 0.0;
                let mut inflow = 0.0;
                for (k, e) in grid.edges(i).iter().enumerate() {
                    let m = moved(self, i, k);
                    let j = e.neighbor as usize;
                    if m > 0.0 {
                        out += m * self.limit[i] * a * self.take[j];
                    } else {
                        inflow += -m * self.limit[j] * self.old[j][1];
                    }
                }
                let room = ((p.max_fraction - a) * area + out).max(0.0);
                self.next[i] = if inflow > room { room / inflow } else { 1.0 };
            }
            std::mem::swap(&mut self.take, &mut self.next);
        }
        // The new state of each cell.
        for i in 0..n {
            if land[i] {
                continue;
            }
            // A cell with a value that is not finite keeps its state for the
            // check of the run.
            let own = [ice[i], fraction[i], snow[i * snow_stride], ground[i]];
            if !own.iter().all(|x| x.is_finite()) {
                continue;
            }
            let area = grid.area(i);
            let [h, a, mass, ts] = self.old[i];
            let (mut vol, mut cover, mut snow_mass) = (h * area, a * area, mass * area);
            let mut heat = 0.0;
            let mut stay = cover;
            for (k, e) in grid.edges(i).iter().enumerate() {
                let m = moved(self, i, k);
                let j = e.neighbor as usize;
                let (w, c) = if m > 0.0 {
                    (-m * self.limit[i] * self.take[j], self.old[i])
                } else {
                    (-m * self.limit[j] * self.take[i], self.old[j])
                };
                vol += w * c[0];
                cover += w * c[1];
                snow_mass += w * c[2];
                if m > 0.0 {
                    stay += w * c[1];
                } else {
                    heat += w * c[1] * c[3];
                }
            }
            if vol <= 0.0 {
                ice[i] = 0.0;
                fraction[i] = 0.0;
                snow[i * snow_stride] = 0.0;
                continue;
            }
            // Rounding can leave a little ice with no cover. The ice stays,
            // under the smallest share.
            let a1 = if cover > 0.0 {
                (cover / area).min(p.max_fraction)
            } else {
                MIN_FRACTION
            };
            ice[i] = vol / area;
            fraction[i] = a1;
            // `f64::max` drops a NaN, and the comparison keeps it.
            let mass = snow_mass / area;
            snow[i * snow_stride] = if mass < 0.0 { 0.0 } else { mass } / a1;
            ground[i] = if cover > 0.0 {
                (stay.max(0.0) * ts + heat) / cover
            } else {
                ts
            };
        }
    }
}
