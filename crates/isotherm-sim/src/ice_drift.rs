//! The drift of the sea ice with the wind. The ice moves in free drift at a
//! share of the wind of the lowest level, turned to the right in the north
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

/// The temperature of the water after the ice of a cell melts at once, if
/// the heat of the water above the freezing point `freezing` melts the mean
/// thickness `ice` and the snow mass `snow_mass` per area of the cell. The
/// water has the heat capacity `capacity` per area, the ice the latent heat
/// `ice_latent` per volume, and the snow the latent heat `fusion` per mass.
/// Ice that drifts into warm water melts this way, so the cell stays open.
pub fn melt_at_once(
    t: f64,
    ice: f64,
    snow_mass: f64,
    freezing: f64,
    capacity: f64,
    ice_latent: f64,
    fusion: f64,
) -> Option<f64> {
    let need = ice * ice_latent + snow_mass * fusion;
    let heat = capacity * (t - freezing);
    (t > freezing && heat >= need).then(|| freezing + (heat - need) / capacity)
}

/// The constants of the drift.
#[derive(Clone, Copy, Debug)]
pub struct DriftParams {
    /// The speed of the ice over the speed of the wind of the lowest level.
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

impl Drift {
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
        let moved = |s: &Self, i: usize, k: usize| -> f64 {
            let e = &grid.edges(i)[k];
            let j = e.neighbor as usize;
            if land[i] || land[j] {
                return 0.0;
            }
            let v = &s.velocity;
            let u: f64 = (0..3)
                .map(|d| 0.5 * (v[i][d] + v[j][d]) * e.normal[d])
                .sum();
            u * e.length * scale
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
            if vol <= 0.0 || cover <= 0.0 {
                ice[i] = 0.0;
                fraction[i] = 0.0;
                snow[i * snow_stride] = 0.0;
                continue;
            }
            let a1 = (cover / area).min(p.max_fraction);
            ice[i] = vol / area;
            fraction[i] = a1;
            snow[i * snow_stride] = (snow_mass / area).max(0.0) / a1;
            ground[i] = (stay.max(0.0) * ts + heat) / cover;
        }
    }
}
