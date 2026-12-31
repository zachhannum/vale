//! The irregular edge of the band that an area brush paints.

use crate::area::{Plane, bilinear, fill};
use crate::heightmap::{Irregularity, UPLIFT_OCTAVES, outline_bend};
use crate::math::{V3, add, normalize};
use crate::par;

/// The cells of the grid in one brush radius.
const CELLS: f64 = 32.0;

/// The most cells of the grid. A longer band gets larger cells.
const MOST_CELLS: f64 = 4e6;

/// How far the edge of the band goes in at an irregularity of 1, in brush
/// radii. A spur comes near to the old edge and does not cross it.
const INSET: f64 = 0.35;

/// The part of the half-width along the middle of a band that is always inside,
/// so the noise does not cut the band.
const CORE: f64 = 0.2;

/// The inside of a band with an irregular edge, on a grid of a plane.
pub struct BandGrid {
    plane: Plane,
    origin: (f64, f64),
    cell: f64,
    /// The number of columns and of rows.
    pub size: (usize, usize),
    /// A value above 0 is inside the band.
    pub values: Vec<f32>,
}

impl BandGrid {
    /// The grid of the band of `rings`. `points` are the places of the pen and
    /// their pressure, for a brush of `radius` radians. The grid is fixed to
    /// `anchor`, so a longer stroke does not move the edge of the band
    /// behind it.
    pub fn new(
        rings: &[Vec<V3>],
        points: &[(V3, f64)],
        radius: f64,
        anchor: V3,
        edge: Irregularity,
    ) -> Option<BandGrid> {
        let plane = Plane::whole(anchor);
        let flat = |ring: &Vec<V3>| ring.iter().map(|&p| plane.to_plane(p)).collect();
        let rings: Vec<Vec<(f64, f64)>> = rings.iter().map(flat).collect();
        let points: Vec<(f64, f64, f64)> = (points.iter())
            .map(|&(p, pressure)| {
                let (x, y) = plane.to_plane(p);
                (x, y, pressure.clamp(0.0, 1.0))
            })
            .collect();
        if points.is_empty() || rings.is_empty() {
            return None;
        }
        let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
        for &(x, y) in rings.iter().flatten() {
            low = [low[0].min(x), low[1].min(y)];
            high = [high[0].max(x), high[1].max(y)];
        }
        let (low, high) = (low.map(|v| v - radius), high.map(|v| v + radius));
        let area = (high[0] - low[0]) * (high[1] - low[1]);
        let cell = (radius / CELLS).max((area / MOST_CELLS).sqrt());
        let origin = (
            (low[0] / cell).floor() * cell,
            (low[1] / cell).floor() * cell,
        );
        let size = (
            ((high[0] - origin.0) / cell).ceil() as usize + 1,
            ((high[1] - origin.1) / cell).ceil() as usize + 1,
        );
        let signed = signed(&rings, origin, cell, size, radius);
        let pressure = nearest_pressure(&points, origin, cell, size, radius);
        let amount = edge.amount();
        let (nx, ny) = size;
        let values = par::cells(nx * ny, |k| {
            let deep = signed[k];
            if deep <= 0.0 {
                return deep as f32;
            }
            let (x, y) = (
                origin.0 + (k % nx) as f64 * cell,
                origin.1 + (k / nx) as f64 * cell,
            );
            // The noise is as strong as the band is wide.
            let wide = pressure.at(x, y);
            let p = plane.dir_at(x, y);
            let by = Irregularity {
                amount: amount * wide,
                ..edge
            };
            let bend = outline_bend(p, radius, by, UPLIFT_OCTAVES);
            let (u, v) = plane.to_plane(normalize(add(p, bend)));
            let out = bilinear(&signed, origin, cell, size, u, v) - deep;
            let inset = INSET * amount * wide * radius;
            let out = if out > 0.0 {
                inset * (out / inset).tanh()
            } else {
                out
            };
            let core = deep - (1.0 - CORE) * wide * radius;
            (deep + out - inset).max(core) as f32
        });
        Some(BandGrid {
            plane,
            origin,
            cell,
            size,
            values,
        })
    }

    /// The unit direction of the place at column `x` and row `y`.
    pub fn dir_at(&self, x: f64, y: f64) -> V3 {
        let (cell, origin) = (self.cell, self.origin);
        self.plane.dir_at(origin.0 + x * cell, origin.1 + y * cell)
    }

    /// The width of a cell, in radians.
    pub fn cell(&self) -> f64 {
        self.cell
    }
}

/// The signed distance of each cell to the rings, up to `most`. It is
/// positive inside the rings.
fn signed(
    rings: &[Vec<(f64, f64)>],
    origin: (f64, f64),
    cell: f64,
    (nx, ny): (usize, usize),
    most: f64,
) -> Vec<f64> {
    let mut near = vec![most * most; nx * ny];
    for ring in rings {
        for (k, &a) in ring.iter().enumerate() {
            let b = ring[(k + 1) % ring.len()];
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let long = dx * dx + dy * dy;
            let span = |a: f64, b: f64, o: f64, n: usize| {
                let from = ((a.min(b) - most - o) / cell).ceil().max(0.0) as usize;
                let to = ((a.max(b) + most - o) / cell).floor().max(0.0) as usize;
                from..(to + 1).min(n)
            };
            for j in span(a.1, b.1, origin.1, ny) {
                let y = origin.1 + j as f64 * cell - a.1;
                for i in span(a.0, b.0, origin.0, nx) {
                    let x = origin.0 + i as f64 * cell - a.0;
                    let t = if long > 0.0 {
                        ((x * dx + y * dy) / long).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let (ex, ey) = (x - t * dx, y - t * dy);
                    let d = &mut near[j * nx + i];
                    *d = d.min(ex * ex + ey * ey);
                }
            }
        }
    }
    let inside = fill(rings, origin, cell, nx, ny);
    (near.iter().zip(inside))
        .map(|(d, inside)| if inside { d.sqrt() } else { -d.sqrt() })
        .collect()
}

/// The pressure of the pen near each place, on a coarse grid.
struct Pressure {
    origin: (f64, f64),
    cell: f64,
    size: (usize, usize),
    values: Vec<f64>,
}

impl Pressure {
    fn at(&self, x: f64, y: f64) -> f64 {
        bilinear(&self.values, self.origin, self.cell, self.size, x, y)
    }
}

/// The pressure of the point that is nearest to each place of a grid with
/// cells of a quarter of a radius.
fn nearest_pressure(
    points: &[(f64, f64, f64)],
    origin: (f64, f64),
    cell: f64,
    (nx, ny): (usize, usize),
    radius: f64,
) -> Pressure {
    let step = (0.25 * radius).max(cell);
    let count = |n: usize| (n as f64 * cell / step).ceil() as usize + 2;
    let size = (count(nx), count(ny));
    let mut near = vec![(f64::MAX, 1.0); size.0 * size.1];
    // A place in the band is at most about one radius from the pen.
    let reach = 2.0 * radius;
    let span = |v: f64, o: f64, n: usize| {
        let from = ((v - reach - o) / step).ceil().max(0.0) as usize;
        let to = ((v + reach - o) / step).floor().max(0.0) as usize;
        from..(to + 1).min(n)
    };
    for &(px, py, pressure) in points {
        for j in span(py, origin.1, size.1) {
            for i in span(px, origin.0, size.0) {
                let x = origin.0 + i as f64 * step - px;
                let y = origin.1 + j as f64 * step - py;
                let d = x * x + y * y;
                let slot = &mut near[j * size.0 + i];
                if d < slot.0 {
                    *slot = (d, pressure);
                }
            }
        }
    }
    Pressure {
        origin,
        cell: step,
        size,
        values: near.into_iter().map(|n| n.1).collect(),
    }
}
