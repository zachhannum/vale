//! The mountain area brush, a prototype of a new Range mode.
//!
//! The user paints the area of the mountains. `Mountains::new` grows a
//! network of rivers from the edge of the area inward and builds the
//! mountains around the rivers (Génevaux et al. 2013). A random flood from
//! the edge gives the tree of the rivers, and the divide forms where the
//! floods from two sides meet. The bed of each river rises upstream with
//! the slope of the stream-power law in balance with uplift, which falls
//! with the square root of the drainage area (Whipple and Tucker 1999). The
//! ground between the rivers rises from the nearest bed at the slope of the
//! hillsides. The mountains only add to the ground from before the stroke.

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::cube::{Elevation, FACES};
use crate::erode::{ErodeBrush, ErodeStep, Erosion};
use crate::flow::Window;
use crate::heightmap::{Heightmap, Limits, TexelRect, hash, noise3};
use crate::islands::fractal_with;
use crate::line::{smoothstep, unit};
use crate::margin::circle_window;
use crate::math::{V3, add, angle, cross, dot, normalize, scale};

/// The height of the highest peak above the ground from before the stroke,
/// in meters, and its limits.
pub const MOUNTAINS_HEIGHT_M: f64 = 3000.0;
pub const MOUNTAINS_HEIGHT_RANGE: (f64, f64) = (200.0, 7000.0);

/// The erode steps after the mountains, and their rate for an erosion
/// setting of 1 and 16 cells in `SIZE_KM`.
pub const MOUNTAINS_ERODE_STEPS: usize = 6;
pub const MOUNTAINS_ERODE_RATE: f64 = 2.0;

/// The length that the sizes of the network scale with, in kilometers.
const SIZE_KM: f64 = 130.0;

/// The spacing of the nodes of the network, in `SIZE_KM`, and the largest
/// number of nodes.
const NODE: f64 = 0.0125;
const MOST_NODES: usize = 3_000_000;
/// The largest shift of a node from its place on the lattice, in node
/// spacings.
const JITTER: f64 = 0.4;

/// The seeded change of the foot from the painted edge, in `SIZE_KM`, and
/// the size of the change.
const WOBBLE: f64 = 0.1;
const WOBBLE_SIZE: f64 = 0.3;

/// The weights of the flood: the distance from the foot, the smooth noise,
/// and the noise of each node.
const PULL: f64 = 0.4;
/// The change of the pull toward the edge from place to place.
const PULL_CHANGE: f64 = 0.3;
/// The largest change of the size of a river from the Variance setting:
/// its bed is lower and its floor wider by up to this part, or higher and
/// narrower.
const SIZE_CHANGE: f64 = 0.6;
/// How much the size of a river changes the slope of its bed: the slope
/// is the size to the power of minus this number.
const SIZE_SLOPE: f64 = 0.5;
const SALT_SIZE: u32 = 0x73_697a;
const SMOOTH: f64 = 0.45;
const WHITE: f64 = 0.12;

/// A node is on a bed if it drains at least `BED` nodes. The slope of a
/// bed falls from its head slope for areas above `CHANNEL` nodes.
const BED: f64 = 1.0;
const CHANNEL: f64 = 5.0;
/// The slope of a river bed where it starts, and the slope of the
/// hillsides.
const HEAD_SLOPE: f64 = 0.25;
const HILL_SLOPE: f64 = 0.6;
/// The half-width of the floor of a valley, in node spacings for each
/// square root of the drainage area in channel areas, and its largest
/// number of those roots.
const FLOOR: (f64, f64) = (0.1, 0.3);
const FLOOR_MOST: (f64, f64) = (4.0, 12.0);
/// The exponent of the drainage area in the slope of a river bed.
const CONCAVITY: (f64, f64) = (0.5, 0.6);

/// The scale of the beds at a height setting of `CALIBRATION_M`, the
/// height setting below which the hillsides get gentler, and the soft cap
/// of the heights as a part of the setting.
const BED_SCALE: f64 = 0.42;
const CALIBRATION_M: f64 = 3000.0;
const HILL_FULL_M: f64 = 1500.0;
const CAP: f64 = 1.0;
/// The part of the cap below which the cap does not change the ground.
const KNEE: f64 = 0.65;

/// The change of the uplift and its size, in `SIZE_KM`.
const HIGH: f64 = 0.45;
const HIGH_SIZE: f64 = 3.0;

/// The half-width of an area at which the foothills have their full
/// width, and the radius of the peak relief near a place, in `SIZE_KM`.
const FULL_WIDTH: f64 = 0.5;
/// The relief of the highest massifs and of the lowest ones, as a part of
/// the height setting, where the area has too little relief of its own.
const MASSIF_TOP: f64 = 1.3;
const MASSIF_LOW: f64 = 0.8;
/// The size of the massifs, in `SIZE_KM`.
const MASSIF_SIZE: f64 = 0.5;
/// The step of the samples of the peak relief, in lattice cells.
const PEAK_STEP: usize = 2;

/// The width of the foothills, in `SIZE_KM`, and the part of the height
/// at the foot.
const FOOTHILLS: f64 = 0.3;
const FOOT: f64 = 0.3;

/// The detail on the slopes, as a part of the height, and its size in
/// `SIZE_KM`.
const DETAIL: f64 = 0.05;
const DETAIL_SIZE: f64 = 0.05;

const SALT_NET: u32 = 0x6e_6574;
const SALT_HIGH: u32 = 0x68_6967;
const SALT_DETAIL: u32 = 0x64_746c;
const SALT_WOBBLE: u32 = 0x77_6262;
const SALT_MASSIF: u32 = 0x6d_7366;

/// How much the broad ground from before the stroke raises the uplift,
/// for a relief of the height setting, and the radius of the broad ground
/// in `SIZE_KM`.
const RELIEF: f64 = 1.0;
const BROAD: f64 = 0.3;
/// The radius of the low ground of the region, in `SIZE_KM`.
const LOW: f64 = 0.6;

/// The broad ground from before the stroke: the mean ground in a circle
/// around each point of a coarse grid on the plane.
#[derive(Clone, Debug)]
struct Ground {
    step: f64,
    first: (i64, i64),
    size: (usize, usize),
    meters: Vec<f64>,
    /// The low ground of the region, with the sea floor at sea level.
    low: Vec<f64>,
}

impl Ground {
    fn new(map: &Heightmap, plane: Plane, b: (f64, f64, f64, f64), cell: f64, s: f64) -> Ground {
        let step = 4.0 * cell;
        let first = (
            (b.0 / step).floor() as i64 - 1,
            (b.1 / step).floor() as i64 - 1,
        );
        let size = (
            ((b.2 / step).ceil() as i64 + 1 - first.0) as usize + 1,
            ((b.3 / step).ceil() as i64 + 1 - first.1) as usize + 1,
        );
        let radius = BROAD * s;
        let elevation = map.elevation();
        let mut meters = vec![0.0; size.0 * size.1];
        let mut low = vec![0.0; size.0 * size.1];
        for j in 0..size.1 {
            for i in 0..size.0 {
                let (x, y) = (
                    (first.0 + i as i64) as f64 * step,
                    (first.1 + j as i64) as f64 * step,
                );
                let mut sum = 0.0;
                let mut count = 0.0;
                for (ring, n) in [(0.0, 1), (0.5, 6), (1.0, 12)] {
                    for k in 0..n {
                        let a = std::f64::consts::TAU * k as f64 / n as f64;
                        let p =
                            plane.dir_at(x + ring * radius * a.cos(), y + ring * radius * a.sin());
                        let (face, tx, ty) = map.texel_of(p);
                        sum += elevation.meters(map.level_before(face, tx, ty));
                        count += 1.0;
                    }
                }
                meters[j * size.0 + i] = sum / count;
                let mut least = f64::INFINITY;
                for (ring, n) in [(0.0, 1), (0.35, 8), (0.7, 12), (1.0, 18)] {
                    for k in 0..n {
                        let a = std::f64::consts::TAU * (k as f64 + 0.5 * ring) / n as f64;
                        let r = LOW * s * ring;
                        let p = plane.dir_at(x + r * a.cos(), y + r * a.sin());
                        let (face, tx, ty) = map.texel_of(p);
                        least =
                            least.min(elevation.meters(map.level_before(face, tx, ty)).max(0.0));
                    }
                }
                low[j * size.0 + i] = least;
            }
        }
        Ground {
            step,
            first,
            size,
            meters,
            low,
        }
    }

    fn at(&self, x: f64, y: f64) -> f64 {
        self.sample(&self.meters, x, y)
    }

    fn low_at(&self, x: f64, y: f64) -> f64 {
        self.sample(&self.low, x, y)
    }

    fn sample(&self, values: &[f64], x: f64, y: f64) -> f64 {
        let (nx, ny) = self.size;
        let fx = (x / self.step - self.first.0 as f64).clamp(0.0, (nx - 1) as f64);
        let fy = (y / self.step - self.first.1 as f64).clamp(0.0, (ny - 1) as f64);
        let (i, j) = ((fx as usize).min(nx - 2), (fy as usize).min(ny - 2));
        let (tx, ty) = (fx - i as f64, fy - j as f64);
        let at = |i: usize, j: usize| values[j * nx + i];
        let a = at(i, j) + (at(i + 1, j) - at(i, j)) * tx;
        let b = at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * tx;
        a + (b - a) * ty
    }
}

/// The long valleys: their distance inside the edge, their half-width,
/// the size of their patches, and the width of the area around a band, in
/// `SIZE_KM`, and how much they lower the weights of the flood.
const TROUGH_AT: (f64, f64) = (0.2, 0.45);
const TROUGH_HALF: f64 = 0.035;
const TROUGH_PATCH: f64 = 0.8;
const TROUGH_WIDE: f64 = 0.3;
const TROUGH_DEPTH: f64 = 0.8;
/// The grain of a plateau: the spacing of its long basins, in `SIZE_KM`,
/// and how much they lower the weights of the flood.
const GRAIN_SPACING: f64 = 0.6;
const GRAIN_DEPTH: f64 = 0.5;

/// The plateau: the width of the margin that drains to the edge, at a
/// setting of 0 and of 1, and the spacing of the inner basins, in
/// `SIZE_KM`. The floors of the basins are at a part of the height setting
/// over the low ground of the region. In the basins, the rivers, the
/// hillsides, and the valley floors are gentler and wider.
const PLATEAU_MARGIN: (f64, f64) = (3.0, 0.9);
const SINK_SPACING: f64 = 1.2;
const PLATEAU_EDGE: f64 = 0.5;
const PLATEAU_LEVEL: f64 = 0.75;
const INNER_SLOPE: f64 = 0.5;
const INNER_HILL: f64 = 0.6;
const INNER_FLOOR: f64 = 1.5;
const SALT_TROUGH: u32 = 0x74_7267;
const SALT_SINK: u32 = 0x73_6e6b;

/// The largest value within `reach` cells along each axis of a grid.
fn max_filter(v: &[f64], nx: usize, ny: usize, reach: usize) -> Vec<f64> {
    let mut rows = vec![f64::MIN; v.len()];
    for j in 0..ny {
        for i in 0..nx {
            let (a, b) = (i.saturating_sub(reach), (i + reach).min(nx - 1));
            rows[j * nx + i] = v[j * nx + a..=j * nx + b]
                .iter()
                .fold(f64::MIN, |m, &x| m.max(x));
        }
    }
    let mut out = vec![f64::MIN; v.len()];
    for j in 0..ny {
        for i in 0..nx {
            let (a, b) = (j.saturating_sub(reach), (j + reach).min(ny - 1));
            out[j * nx + i] = (a..=b).fold(f64::MIN, |m, jj| m.max(rows[jj * nx + i]));
        }
    }
    out
}

/// The mean within `reach` cells along each axis of a grid.
fn box_blur(v: &[f64], nx: usize, ny: usize, reach: usize) -> Vec<f64> {
    let pass = |v: &[f64], along_x: bool| {
        let mut out = vec![0.0; v.len()];
        for j in 0..ny {
            for i in 0..nx {
                let (c, len) = if along_x { (i, nx) } else { (j, ny) };
                let (a, b) = (c.saturating_sub(reach), (c + reach).min(len - 1));
                let sum: f64 = (a..=b)
                    .map(|q| {
                        if along_x {
                            v[j * nx + q]
                        } else {
                            v[q * nx + i]
                        }
                    })
                    .sum();
                out[j * nx + i] = sum / (b - a + 1) as f64;
            }
        }
        out
    };
    pass(&pass(v, true), false)
}

/// The distance from a change of the area within which the rivers flood
/// again, in `SIZE_KM`.
const FREEZE: f64 = 0.3;

/// Whether the river from node `k` reaches node `q`.
fn reaches(down: &[usize], mut k: usize, q: usize) -> bool {
    let mut steps = 0;
    while k != usize::MAX && steps < down.len() {
        if k == q {
            return true;
        }
        k = down[k];
        steps += 1;
    }
    false
}

/// The index of a point on the grid of the anchor in a lattice.
fn index_of(first: (i64, i64), nx: usize, ny: usize, gi: i64, gj: i64) -> Option<usize> {
    let (i, j) = (gi - first.0, gj - first.1);
    (i >= 0 && j >= 0 && i < nx as i64 && j < ny as i64).then(|| j as usize * nx + i as usize)
}

/// The side of a tile of `Mountains::changes`, in lattice cells.
const TILE: i64 = 32;

/// The parts of the plane of an area where its mountains changed, as
/// rectangles.
#[derive(Clone, Debug)]
pub struct MountainChanges {
    rects: Vec<[f64; 4]>,
}

impl MountainChanges {
    /// The number of rectangles.
    pub fn len(&self) -> usize {
        self.rects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }
}

/// The settings of a mountain area.
#[derive(Clone, Debug, PartialEq)]
pub struct MountainArea {
    /// The rings of the area as unit directions. A point inside an odd
    /// number of rings is in the area, so a ring inside another one is a
    /// hole.
    pub rings: Vec<Vec<V3>>,
    /// The first place that the user painted. The lattice of the network
    /// and the seed are fixed to it, so more paint changes only the
    /// mountains near the new paint.
    pub anchor: V3,
    /// The height of the highest peak above the ground from before the
    /// stroke, in meters.
    pub height_m: f64,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    pub seed: u32,
    pub limits: Limits,
    /// How much of the interior of a wide area drains into inner basins
    /// at a plateau, from 0 to 1. At 0, all rivers run to the edge.
    pub plateau: f64,
    /// How wide and deep the large valleys are, from 0 to 1. At 0, the
    /// valleys are narrow, and at 1 the large ones have wide floors and
    /// cut deep into the range.
    pub valleys: f64,
    /// How much the large rivers and their basins differ in size, from 0
    /// to 1. At 0, the basins along the edge have about the same size.
    pub variance: f64,
}

/// One piece of a river: a straight bed from one node to the node below
/// it, in plane coordinates, with the heights of its ends in meters.
#[derive(Clone, Copy, Debug)]
struct Bed {
    x: (f64, f64),
    y: (f64, f64),
    z: (f64, f64),
    /// The ground at the outlet of the river, in meters.
    base: f64,
    /// The slope of the hillsides from the bed, as a part of the slope of
    /// the hillsides.
    hill: f64,
    /// The half-width of the floor of the valley, in radians.
    floor: f64,
}

/// A plane tangent to the sphere at the middle of the area. A place has
/// the angles from the middle to the east and to the north.
#[derive(Clone, Copy, Debug)]
struct Plane {
    center: V3,
    east: V3,
    north: V3,
}

impl Plane {
    fn new(center: V3) -> Plane {
        let up = if center[2].abs() > 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        let east = normalize(cross(up, center));
        Plane {
            center,
            east,
            north: cross(center, east),
        }
    }

    fn dir_at(self, x: f64, y: f64) -> V3 {
        normalize(add(
            self.center,
            add(scale(self.east, x.tan()), scale(self.north, y.tan())),
        ))
    }

    fn to_plane(self, p: V3) -> (f64, f64) {
        let c = dot(p, self.center);
        (dot(p, self.east).atan2(c), dot(p, self.north).atan2(c))
    }
}

/// The mountains of an area, ready to lay.
#[derive(Clone, Debug)]
pub struct Mountains {
    area: MountainArea,
    plane: Plane,
    /// The lattice: its first place, the index of that place on the grid
    /// of the anchor, its spacing, and its size.
    origin: (f64, f64),
    first: (i64, i64),
    /// A hash of the drainage, the bed height, and the foot of each
    /// lattice point. A point with a new hash changes the mountains near
    /// it.
    marks: Vec<u64>,
    /// The lattice point that each point drains into, on the grid of the
    /// anchor, and the height of its bed and its drainage area.
    downs: Vec<Option<(i64, i64)>>,
    z: Vec<f64>,
    areas: Vec<f64>,
    cell: f64,
    size: (usize, usize),
    /// The distance of each lattice point to the foot, in radians. It is
    /// negative outside the area.
    foot: Vec<f64>,
    /// The half-width of the area near each lattice point, in radians.
    half: Vec<f64>,
    /// The highest relief near each point of a grid with a step of
    /// `PEAK_STEP` lattice cells, in meters, and the size of the grid.
    peak: Vec<f64>,
    peak_size: (usize, usize),
    /// The beds in buckets of `BUCKET` cells.
    buckets: Vec<Vec<Bed>>,
    bucket_origin: (f64, f64),
    bucket: f64,
    count: (usize, usize),
    /// The scale of the beds, and the slope of the hillsides in meters per
    /// radian.
    scale: f64,
    hill: f64,
    seed: u32,
    elevation: Elevation,
    /// The broad ground from before the stroke.
    ground: Ground,
    /// The middle of the area and the largest angle from it to the area.
    middle: V3,
    reach: f64,
}

/// Smooth noise at a place of the plane, from about -1 to 1.
fn smooth2(x: f64, y: f64, size: f64, seed: u32) -> f64 {
    noise3([x / size, y / size, 0.37], seed)[0]
}

/// The distance of each cell of a grid to the nearest cell of the other
/// kind, in cells, by two passes of a chamfer of 3 by 3 cells.
fn chamfer(inside: &[bool], nx: usize, ny: usize) -> Vec<f64> {
    let big = 1e9;
    let mut d: Vec<f64> = vec![big; nx * ny];
    for j in 0..ny {
        for i in 0..nx {
            let k = j * nx + i;
            let edge = [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .any(|&(di, dj)| {
                    let (x, y) = (i as i64 + di, j as i64 + dj);
                    x >= 0
                        && y >= 0
                        && x < nx as i64
                        && y < ny as i64
                        && inside[y as usize * nx + x as usize] != inside[k]
                });
            if edge {
                d[k] = 0.5;
            }
        }
    }
    let s = std::f64::consts::SQRT_2;
    let pass = |d: &mut Vec<f64>, forward: bool| {
        let steps: [(i64, i64, f64); 4] = if forward {
            [(-1, 0, 1.0), (0, -1, 1.0), (-1, -1, s), (1, -1, s)]
        } else {
            [(1, 0, 1.0), (0, 1, 1.0), (1, 1, s), (-1, 1, s)]
        };
        let rows: Vec<usize> = if forward {
            (0..ny).collect()
        } else {
            (0..ny).rev().collect()
        };
        for j in rows {
            let cols: Vec<usize> = if forward {
                (0..nx).collect()
            } else {
                (0..nx).rev().collect()
            };
            for i in cols {
                let k = j * nx + i;
                for &(di, dj, w) in &steps {
                    let (x, y) = (i as i64 + di, j as i64 + dj);
                    if x >= 0 && y >= 0 && x < nx as i64 && y < ny as i64 {
                        let q = d[y as usize * nx + x as usize] + w;
                        if q < d[k] {
                            d[k] = q;
                        }
                    }
                }
            }
        }
    };
    pass(&mut d, true);
    pass(&mut d, false);
    d
}

impl Mountains {
    /// Grows the rivers of an area and builds its mountains. `map` holds the
    /// ground from before the stroke, and `face_size` is its face size.
    pub fn new(area: MountainArea, map: &Heightmap) -> Mountains {
        Mountains::grow(area, map, None)
    }

    /// Grows the rivers of an area after more paint. `old` holds the
    /// mountains of the area before the paint. Far from the change, the
    /// nodes keep their old rivers and heights, so the old mountains stay.
    /// Near the change, the flood runs again, and the new rivers join the
    /// old ones.
    pub fn grow(area: MountainArea, map: &Heightmap, old: Option<&Mountains>) -> Mountains {
        let area = MountainArea {
            height_m: area
                .height_m
                .clamp(MOUNTAINS_HEIGHT_RANGE.0, MOUNTAINS_HEIGHT_RANGE.1),
            world_km: area.world_km.max(1.0),
            ..area
        };
        let s = SIZE_KM / area.world_km;
        let v = area.valleys.clamp(0.0, 1.0);
        let lerp = |r: (f64, f64)| r.0 + (r.1 - r.0) * v;
        let (floor, floor_most, concavity) = (lerp(FLOOR), lerp(FLOOR_MOST), lerp(CONCAVITY));
        let variance = area.variance.clamp(0.0, 1.0);
        let m_per_rad = area.world_km * 1000.0;
        let all: Vec<V3> = area.rings.iter().flatten().copied().collect();
        let middle = normalize(all.iter().fold([0.0; 3], |a, &p| add(a, p)));
        let reach = all.iter().map(|&p| angle(p, middle)).fold(0.0, f64::max);
        let plane = Plane::new(area.anchor);
        let seed = crate::hotspot::place_seed(area.seed, area.anchor);
        let rings: Vec<Vec<(f64, f64)>> = (area.rings.iter())
            .map(|ring| ring.iter().map(|&p| plane.to_plane(p)).collect())
            .collect();

        // The lattice over the area, with room for the foot outside it.
        let pad = 0.1 * s;
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in rings.iter().flatten() {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        let texel = std::f64::consts::FRAC_PI_2 / map.face_size() as f64;
        let mut cell = (NODE * s).max(texel);
        while ((x1 - x0 + 2.0 * pad) / cell).ceil() * ((y1 - y0 + 2.0 * pad) / cell).ceil()
            > MOST_NODES as f64
        {
            cell *= 2.0;
        }
        // The lattice points are on a grid fixed to the anchor.
        let first = (
            ((x0 - pad) / cell).floor() as i64,
            ((y0 - pad) / cell).floor() as i64,
        );
        let (x0, y0) = (first.0 as f64 * cell, first.1 as f64 * cell);
        let (x1, y1) = (x1 + pad, y1 + pad);
        let nx = ((x1 - x0) / cell).ceil() as usize + 1;
        let ny = ((y1 - y0) / cell).ceil() as usize + 1;
        let n = nx * ny;

        // Which lattice points are in the area: the even-odd rule along each
        // row.
        let mut inside = vec![false; n];
        for j in 0..ny {
            let y = y0 + j as f64 * cell;
            let mut xs: Vec<f64> = Vec::new();
            for ring in &rings {
                for k in 0..ring.len() {
                    let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                    if (a.1 > y) != (b.1 > y) {
                        xs.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
                    }
                }
            }
            xs.sort_by(f64::total_cmp);
            for pair in xs.chunks(2) {
                if pair.len() < 2 {
                    continue;
                }
                let i0 = ((pair[0] - x0) / cell).ceil().max(0.0) as usize;
                let i1 = (((pair[1] - x0) / cell).floor() as i64).min(nx as i64 - 1);
                for i in i0..=(i1.max(-1) as usize).min(nx - 1) {
                    if i1 >= 0 {
                        inside[j * nx + i] = true;
                    }
                }
            }
        }
        // The signed distance to the foot. A seeded change moves the foot a
        // little from the painted edge.
        let d = chamfer(&inside, nx, ny);
        let mut foot = vec![0.0; n];
        for k in 0..n {
            let (x, y) = (x0 + (k % nx) as f64 * cell, y0 + (k / nx) as f64 * cell);
            let wobble = WOBBLE
                * s
                * (0.65 * smooth2(x, y, WOBBLE_SIZE * s, seed ^ SALT_WOBBLE)
                    + 0.35 * smooth2(x, y, 0.35 * WOBBLE_SIZE * s, seed ^ SALT_WOBBLE ^ 1));
            let signed = if inside[k] { d[k] } else { -d[k] } * cell;
            foot[k] = signed + wobble;
        }

        // The half-width of the area near each point: the largest distance
        // to the foot within the full width, smoothed.
        let full_cells = (FULL_WIDTH * s / cell).round() as usize;
        let half = box_blur(
            &max_filter(&foot, nx, ny, full_cells),
            nx,
            ny,
            full_cells / 2,
        );

        // The nodes, moved from the lattice points.
        let pos: Vec<(f64, f64)> = (0..n)
            .map(|k| {
                let (i, j) = (k % nx, k / nx);
                let (gi, gj) = (first.0 + i as i64, first.1 + j as i64);
                let h = hash(gi as u32, gj as u32, seed, SALT_NET);
                let ju = (2.0 * unit(h) - 1.0) * JITTER;
                let jv = (2.0 * unit(hash(h, 1, 0, 0)) - 1.0) * JITTER;
                (x0 + (i as f64 + ju) * cell, y0 + (j as f64 + jv) * cell)
            })
            .collect();
        let outlet: Vec<bool> = foot.iter().map(|&f| f <= 0.0).collect();
        // The long valleys: bands at a seeded distance inside the edge,
        // where the area is wide enough, so they run along the range. The
        // flood runs along a band first, and its river leaves the range
        // where the band ends.
        let wide_cells = (TROUGH_WIDE * s / cell).round() as usize;
        let wide = max_filter(&foot, nx, ny, wide_cells);
        let trough = |k: usize, x: f64, y: f64| {
            let at = (TROUGH_AT.0
                + (TROUGH_AT.1 - TROUGH_AT.0)
                    * (0.5 + 0.5 * smooth2(x, y, 3.0 * s, seed ^ SALT_TROUGH ^ 1))
                + 0.06 * smooth2(x, y, 0.5 * s, seed ^ SALT_TROUGH ^ 2))
                * s;
            let on = smoothstep(
                0.15,
                0.35,
                smooth2(x, y, TROUGH_PATCH * s, seed ^ SALT_TROUGH),
            );
            let room = smoothstep(at + 0.1 * s, at + 0.25 * s, wide[k]);
            let x2 = ((foot[k] - at) / (TROUGH_HALF * s)).powi(2);
            TROUGH_DEPTH * on * room * (-x2).exp()
        };
        // The inner basins of a plateau: seeded outlets far inside the edge.
        let margin = (PLATEAU_MARGIN.0 + (PLATEAU_MARGIN.1 - PLATEAU_MARGIN.0) * area.plateau) * s;
        // The high zone of the plateau, with an uneven edge and bays.
        let high: Vec<bool> = (0..n)
            .map(|k| {
                let (x, y) = (x0 + (k % nx) as f64 * cell, y0 + (k / nx) as f64 * cell);
                let edge = margin
                    + PLATEAU_EDGE
                        * s
                        * (0.7 * smooth2(x, y, 0.8 * s, seed ^ SALT_SINK ^ 2)
                            + 0.3 * smooth2(x, y, 0.25 * s, seed ^ SALT_SINK ^ 3));
                area.plateau > 0.0 && !outlet[k] && foot[k] > edge
            })
            .collect();
        let mut sink = vec![false; n];
        if area.plateau > 0.0 {
            let step = SINK_SPACING * s;
            let (g0, g1) = ((x0 / step).floor() as i64, (y0 / step).floor() as i64);
            let (h0, h1) = ((x1 / step).ceil() as i64, (y1 / step).ceil() as i64);
            for gj in g1..=h1 {
                for gi in g0..=h0 {
                    let h = hash(gi as u32, gj as u32, seed, SALT_SINK);
                    let px = (gi as f64 + 0.15 + 0.7 * unit(h)) * step;
                    let py = (gj as f64 + 0.15 + 0.7 * unit(hash(h, 1, 0, 0))) * step;
                    let i = ((px - x0) / cell).round();
                    let j = ((py - y0) / cell).round();
                    if i < 0.0 || j < 0.0 || i >= nx as f64 || j >= ny as f64 {
                        continue;
                    }
                    let k = j as usize * nx + i as usize;
                    if high[k] {
                        sink[k] = true;
                    }
                }
            }
        }
        let weight: Vec<f64> = (0..n)
            .map(|k| {
                let (x, y) = pos[k];
                if outlet[k] {
                    return foot[k] / s;
                }
                if sink[k] {
                    return PULL * margin / s;
                }
                // In the high zone, long basins lie parallel to its edge.
                let grain = if high[k] {
                    let phase = foot[k] / (GRAIN_SPACING * s)
                        + 0.6 * smooth2(x, y, 1.2 * s, seed ^ SALT_SINK ^ 4)
                        + 0.3 * smooth2(x, y, 0.4 * s, seed ^ SALT_SINK ^ 5);
                    let patch = smoothstep(-0.3, 0.4, smooth2(x, y, 1.0 * s, seed ^ SALT_SINK ^ 6));
                    GRAIN_DEPTH * patch * 0.5 * (1.0 + (std::f64::consts::TAU * phase).cos())
                } else {
                    0.0
                };
                // The pull toward the edge changes from place to place, so
                // some rivers run straight out and others wander.
                let pull =
                    PULL * (1.0 + PULL_CHANGE * smooth2(x, y, 1.5 * s, seed ^ SALT_SIZE)).max(0.2);
                -trough(k, x, y) - grain
                    + pull * foot[k] / s
                    + SMOOTH
                        * (0.4 * smooth2(x, y, 1.0 * s, seed ^ 2)
                            + 0.4 * smooth2(x, y, 0.35 * s, seed)
                            + 0.2 * smooth2(x, y, 0.12 * s, seed ^ 1))
                    + WHITE
                        * unit(hash(
                            (first.0 + (k % nx) as i64) as u32,
                            (first.1 + (k / nx) as i64) as u32,
                            seed,
                            SALT_NET ^ 7,
                        ))
            })
            .collect();

        // The flood: from the outlets, the node of the least weight next to
        // the flooded nodes drains into the node that reached it first.
        // A node far from the change keeps the river of `old`.
        let old = old.filter(|o| o.cell == cell && o.plane.center == plane.center);
        let mut down = vec![usize::MAX; n];
        let mut kept: Vec<Option<usize>> = vec![None; n];
        if let Some(old) = old {
            let index = |m: &Mountains, gi: i64, gj: i64| {
                let (i, j) = (gi - m.first.0, gj - m.first.1);
                (i >= 0 && j >= 0 && i < m.size.0 as i64 && j < m.size.1 as i64)
                    .then(|| j as usize * m.size.0 + i as usize)
            };
            let global = |k: usize| (first.0 + (k % nx) as i64, first.1 + (k / nx) as i64);
            let changed: Vec<bool> = (0..n)
                .map(|k| {
                    let (gi, gj) = global(k);
                    let Some(ko) = index(old, gi, gj) else {
                        return foot[k] > -0.1 * s;
                    };
                    Some(ko).is_none_or(|ko| {
                        (old.foot[ko] - foot[k]).abs() > 0.25 * cell
                            || (old.foot[ko] <= 0.0) != outlet[k]
                    })
                })
                .collect();
            let near = chamfer(&changed, nx, ny);
            for k in 0..n {
                if changed[k] || outlet[k] || near[k] * cell < FREEZE * s {
                    continue;
                }
                let (gi, gj) = global(k);
                let Some(ko) = index(old, gi, gj) else {
                    continue;
                };
                let Some((di, dj)) = old.downs[ko] else {
                    continue;
                };
                if let Some(q) = index_of(first, nx, ny, di, dj) {
                    kept[k] = Some(ko);
                    down[k] = q;
                }
            }
        }
        let kept_any = kept.iter().any(Option::is_some);
        let key = |w: f64| Reverse((w * 1e9) as i64);
        // The flood runs two times. First the inner basins flood the high
        // zone of a plateau, and then the outlets at the edge flood the rest,
        // with any part of the high zone that no inner basin reached.
        let mut done = vec![false; n];
        for stage in 0..2 {
            let mut heap = BinaryHeap::new();
            for k in 0..n {
                let seed_here = if stage == 0 {
                    sink[k] || (kept[k].is_some() && high[k])
                } else {
                    outlet[k] || (kept[k].is_some() && !high[k])
                };
                if seed_here && !done[k] {
                    done[k] = true;
                    heap.push((key(weight[k]), k));
                }
            }
            while let Some((_, k)) = heap.pop() {
                let (i, j) = ((k % nx) as i64, (k / nx) as i64);
                for (di, dj) in [
                    (1, 0),
                    (-1, 0),
                    (0, 1),
                    (0, -1),
                    (1, 1),
                    (1, -1),
                    (-1, 1),
                    (-1, -1),
                ] {
                    let (x, y) = (i + di, j + dj);
                    if x < 0 || y < 0 || x >= nx as i64 || y >= ny as i64 {
                        continue;
                    }
                    let q = y as usize * nx + x as usize;
                    if !done[q] && (stage == 1 || high[q]) && !(kept_any && reaches(&down, k, q)) {
                        done[q] = true;
                        down[q] = k;
                        heap.push((key(weight[q]), q));
                    }
                }
            }
        }
        // A node that no flooded node could take without a loop drains into
        // its lowest neighbor that is not above it.
        for k in 0..n {
            if !done[k] {
                let (i, j) = ((k % nx) as i64, (k / nx) as i64);
                for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (x, y) = (i + di, j + dj);
                    if x < 0 || y < 0 || x >= nx as i64 || y >= ny as i64 {
                        continue;
                    }
                    let q = y as usize * nx + x as usize;
                    if done[q] && !reaches(&down, q, k) {
                        down[k] = q;
                        done[k] = true;
                        break;
                    }
                }
            }
        }
        // The drainage areas, from the heads down: a node adds its area to
        // the node below it after all the nodes above it.
        let mut area_of = vec![1.0; n];
        let mut above = vec![0u32; n];
        for k in 0..n {
            if down[k] != usize::MAX {
                above[down[k]] += 1;
            }
        }
        let mut ready: Vec<usize> = (0..n).filter(|&k| above[k] == 0).collect();
        while let Some(k) = ready.pop() {
            let d = down[k];
            if d != usize::MAX {
                area_of[d] += area_of[k];
                above[d] -= 1;
                if above[d] == 0 {
                    ready.push(d);
                }
            }
        }
        // A kept node keeps its old area and height.
        if let Some(old) = old {
            for k in 0..n {
                if let Some(ko) = kept[k] {
                    area_of[k] = old.areas[ko];
                }
            }
        }
        // The ground: the broad ground around each place, and the ground at
        // the outlet of each river, where the river leaves the area.
        let ground = Ground::new(map, plane, (x0, y0, x1, y1), cell, s);
        let point_m = |x: f64, y: f64| {
            let (face, i, j) = map.texel_of(plane.dir_at(x, y));
            map.elevation().meters(map.level_before(face, i, j))
        };
        let height_m = area.height_m;
        let uplift = |x: f64, y: f64, base: f64| {
            // High ground from before raises the mountains, so a range that
            // is already there keeps its broad shape.
            let relief = (ground.at(x, y) - base).max(0.0);
            (1.0 + HIGH * smooth2(x, y, HIGH_SIZE * s, seed ^ SALT_HIGH)).max(0.2)
                * (1.0 + 0.2 * smooth2(x, y, 0.8 * s, seed ^ SALT_HIGH ^ 1))
                * (1.0 + RELIEF * relief / height_m)
        };
        // The heights rise from the outlets up the rivers. A kept node keeps
        // its old height, but it is not below the node that it drains into.
        let mut ups: Vec<Vec<usize>> = vec![Vec::new(); n];
        for k in 0..n {
            if down[k] != usize::MAX {
                ups[down[k]].push(k);
            }
        }
        let mut order: Vec<usize> = (0..n).filter(|&k| down[k] == usize::MAX).collect();
        let mut at = 0;
        while at < order.len() {
            let k = order[at];
            at += 1;
            order.extend(ups[k].iter().copied());
        }
        // The ground at the outlet of each river, and whether the river
        // ends in an inner basin of a plateau.
        let mut base = vec![0.0; n];
        let mut inner = vec![false; n];
        // Each river has a seeded size, which its tributaries take.
        let mut size = vec![1.0; n];
        for &k in &order {
            if down[k] == usize::MAX {
                let (x, y) = pos[k];
                if sink[k] {
                    let level =
                        PLATEAU_LEVEL * (1.0 + 0.1 * smooth2(x, y, 2.0 * s, seed ^ SALT_SINK));
                    base[k] = ground.low_at(x, y) + level * area.height_m;
                    inner[k] = true;
                } else {
                    // A river that reaches the sea ends at sea level.
                    base[k] = point_m(x, y).max(0.0);
                }
                let (gi, gj) = (first.0 + (k % nx) as i64, first.1 + (k / nx) as i64);
                let u = unit(hash(gi as u32, gj as u32, seed, SALT_SIZE));
                size[k] = 1.0 + variance * SIZE_CHANGE * (2.0 * u - 1.0);
            } else {
                base[k] = base[down[k]];
                size[k] = size[down[k]];
                inner[k] = inner[down[k]];
            }
        }
        let mut z = vec![0.0; n];
        for &k in &order {
            let d = down[k];
            if d == usize::MAX || outlet[k] {
                continue;
            }
            if let (Some(ko), Some(old)) = (kept[k], old) {
                z[k] = old.z[ko].max(z[d] + 1.0);
                continue;
            }
            let (px, py) = pos[k];
            let (qx, qy) = pos[d];
            let len = (px - qx).hypot(py - qy) * m_per_rad;
            let gentle = if inner[k] { INNER_SLOPE } else { 1.0 } * size[k].powf(-SIZE_SLOPE);
            let slope = HEAD_SLOPE
                * gentle
                * uplift(px, py, base[k])
                * (area_of[k] / CHANNEL).max(1.0).powf(-concavity);
            z[k] = z[d] + slope * len;
        }

        // The beds, with each node moved toward the nodes above and below
        // it, so the beds bend smoothly.
        let mut main_up = vec![usize::MAX; n];
        for k in 0..n {
            let d = down[k];
            if d != usize::MAX && (main_up[d] == usize::MAX || area_of[k] > area_of[main_up[d]]) {
                main_up[d] = k;
            }
        }
        let smooth_pos = |k: usize| {
            let (x, y) = pos[k];
            let (mut sx, mut sy, mut w) = (2.0 * x, 2.0 * y, 2.0);
            for q in [down[k], main_up[k]] {
                if q != usize::MAX {
                    sx += pos[q].0;
                    sy += pos[q].1;
                    w += 1.0;
                }
            }
            (sx / w, sy / w)
        };
        let bucket = 4.0 * cell;
        let count = (
            ((x1 - x0) / bucket).ceil() as usize + 2,
            ((y1 - y0) / bucket).ceil() as usize + 2,
        );
        let origin = (x0 - cell, y0 - cell);
        let mut buckets = vec![Vec::new(); count.0 * count.1];
        let mut put = |bed: Bed| {
            let bx = ((0.5 * (bed.x.0 + bed.x.1) - origin.0) / bucket)
                .floor()
                .max(0.0) as usize;
            let by = ((0.5 * (bed.y.0 + bed.y.1) - origin.1) / bucket)
                .floor()
                .max(0.0) as usize;
            buckets[by.min(count.1 - 1) * count.0 + bx.min(count.0 - 1)].push(bed);
        };
        for k in 0..n {
            let d = down[k];
            if d == usize::MAX || outlet[k] || area_of[k] < BED {
                continue;
            }
            let (px, py) = smooth_pos(k);
            let (qx, qy) = smooth_pos(d);
            put(Bed {
                x: (px, qx),
                y: (py, qy),
                z: (z[k], z[d]),
                base: base[k],
                floor: (floor * cell * ((area_of[k] / CHANNEL).sqrt().min(floor_most) - 1.0))
                    .max(0.0)
                    * if inner[k] { INNER_FLOOR } else { 1.0 }
                    * size[k],
                hill: if inner[k] { INNER_HILL } else { 1.0 },
            });
        }
        // The foot is at the height of the ground: each outlet next to the
        // area is a bed of no length at zero.
        for k in 0..n {
            if !outlet[k] {
                continue;
            }
            let (i, j) = ((k % nx) as i64, (k / nx) as i64);
            let next = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(di, dj)| {
                let (x, y) = (i + di, j + dj);
                x >= 0
                    && y >= 0
                    && x < nx as i64
                    && y < ny as i64
                    && !outlet[y as usize * nx + x as usize]
            });
            if next {
                let (px, py) = pos[k];
                put(Bed {
                    x: (px, px),
                    y: (py, py),
                    z: (0.0, 0.0),
                    base: base[k],
                    floor: 0.0,
                    hill: 1.0,
                });
            }
        }
        let downs: Vec<Option<(i64, i64)>> = (0..n)
            .map(|k| {
                (down[k] != usize::MAX).then(|| {
                    let q = down[k];
                    (first.0 + (q % nx) as i64, first.1 + (q / nx) as i64)
                })
            })
            .collect();
        let marks: Vec<u64> = (0..n)
            .map(|k| {
                let d = if down[k] == usize::MAX {
                    u64::MAX
                } else {
                    let q = down[k];
                    (((first.1 + (q / nx) as i64) as u64) << 32)
                        ^ ((first.0 + (q % nx) as i64) as u64)
                };
                let z = (z[k] as f32).to_bits() as u64;
                let w = u64::from((half[k] as f32).to_bits()).rotate_left(17);
                d.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (z << 1) ^ w ^ u64::from(outlet[k])
            })
            .collect();
        let mut mountains = Mountains {
            plane,
            origin: (x0, y0),
            first,
            marks,
            downs,
            z,
            areas: area_of,
            cell,
            size: (nx, ny),
            foot,
            half,
            peak: Vec::new(),
            peak_size: (0, 0),
            buckets,
            bucket_origin: origin,
            bucket,
            count,
            scale: 1.0,
            hill: HILL_SLOPE * m_per_rad,
            seed,
            elevation: map.elevation(),
            ground,
            middle,
            reach: reach + pad,
            area,
        };

        // The heights have a fixed scale, so that more paint does not
        // change the heights far from it. A range as wide as the Alps has
        // about the height of the setting, and a soft cap keeps a wider
        // range near it.
        let h = mountains.area.height_m;
        mountains.scale = BED_SCALE * h / CALIBRATION_M;
        mountains.hill *= (h / HILL_FULL_M).min(1.0);
        mountains.find_peaks();
        mountains
    }

    /// Finds the highest relief near each place: the relief over the
    /// outlets at a grid of samples, with the largest value within
    /// `FULL_WIDTH`, smoothed. The marks take it, so a change of the peak
    /// relief changes the mountains near it.
    fn find_peaks(&mut self) {
        let (nx, ny) = self.size;
        let (px, py) = (nx.div_ceil(PEAK_STEP), ny.div_ceil(PEAK_STEP));
        let step = PEAK_STEP as f64 * self.cell;
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let all: Vec<usize> = (0..py).collect();
        let chunk = py.div_ceil(threads).max(1);
        let rows: Vec<Vec<f64>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (all.chunks(chunk))
                .map(|js| {
                    let m = &*self;
                    scope.spawn(move || {
                        let mut out = Vec::with_capacity(js.len() * px);
                        for &j in js {
                            for i in 0..px {
                                let x = m.origin.0 + i as f64 * step;
                                let y = m.origin.1 + j as f64 * step;
                                let (raw, base) = m.raw_with(x, y, m.scale, m.hill);
                                out.push((raw - base).max(0.0));
                            }
                        }
                        out
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let relief: Vec<f64> = rows.concat();
        let s = SIZE_KM / self.area.world_km;
        let reach = (FULL_WIDTH * s / step).round() as usize;
        let peak = box_blur(&max_filter(&relief, px, py, reach), px, py, reach / 2);
        for (k, mark) in self.marks.iter_mut().enumerate() {
            let (i, j) = ((k % nx) / PEAK_STEP, (k / nx) / PEAK_STEP);
            let bits = u64::from((peak[j * px + i] as f32).to_bits());
            *mark ^= bits.rotate_left(41);
        }
        self.peak = peak;
        self.peak_size = (px, py);
    }

    /// The highest relief near a place of the plane, in meters.
    fn peak_at(&self, x: f64, y: f64) -> f64 {
        let (px, py) = self.peak_size;
        let step = PEAK_STEP as f64 * self.cell;
        let fx = ((x - self.origin.0) / step).clamp(0.0, (px - 1) as f64);
        let fy = ((y - self.origin.1) / step).clamp(0.0, (py - 1) as f64);
        let (i, j) = (
            (fx as usize).min(px.saturating_sub(2)),
            (fy as usize).min(py.saturating_sub(2)),
        );
        let (i1, j1) = ((i + 1).min(px - 1), (j + 1).min(py - 1));
        let (tx, ty) = (fx - i as f64, fy - j as f64);
        let at = |i: usize, j: usize| self.peak[j * px + i];
        let a = at(i, j) + (at(i1, j) - at(i, j)) * tx;
        let b = at(i, j1) + (at(i1, j1) - at(i, j1)) * tx;
        a + (b - a) * ty
    }

    /// The distance to the foot at a place of the plane, in radians, from
    /// the lattice.
    fn foot_at(&self, x: f64, y: f64) -> f64 {
        self.lattice_at(&self.foot, x, y)
    }

    /// A value of the lattice at a place of the plane, between the points.
    fn lattice_at(&self, v: &[f64], x: f64, y: f64) -> f64 {
        let (nx, ny) = self.size;
        let fx = ((x - self.origin.0) / self.cell).clamp(0.0, (nx - 1) as f64);
        let fy = ((y - self.origin.1) / self.cell).clamp(0.0, (ny - 1) as f64);
        let (i, j) = ((fx as usize).min(nx - 2), (fy as usize).min(ny - 2));
        let (tx, ty) = (fx - i as f64, fy - j as f64);
        let at = |i: usize, j: usize| v[j * nx + i];
        let a = at(i, j) + (at(i + 1, j) - at(i, j)) * tx;
        let b = at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * tx;
        a + (b - a) * ty
    }

    /// The part of the full width that the area has at a place, from 0
    /// to 1.
    fn width_part(&self, x: f64, y: f64) -> f64 {
        let s = SIZE_KM / self.area.world_km;
        (self.lattice_at(&self.half, x, y) / (FULL_WIDTH * s)).clamp(0.0, 1.0)
    }

    /// The part of the height near the foot: the foothills are lower. A
    /// narrow area has narrow foothills.
    fn foothills(&self, x: f64, y: f64, width: f64) -> f64 {
        let s = SIZE_KM / self.area.world_km;
        let reach = FOOTHILLS * s * width.max(0.05);
        FOOT + (1.0 - FOOT) * smoothstep(0.0, reach, self.foot_at(x, y))
    }

    /// The height at a place of the plane with a scale of the beds and a
    /// slope of the hillsides: the least of the heights that the hillsides
    /// from the nearby beds give.
    fn raw_with(&self, x: f64, y: f64, scale: f64, hill: f64) -> (f64, f64) {
        let o = self.bucket_origin;
        let bx = ((x - o.0) / self.bucket).floor() as i64;
        let by = ((y - o.1) / self.bucket).floor() as i64;
        let mut best = f64::INFINITY;
        let mut base = 0.0;
        for ring in 1..=4i64 {
            for v in by - ring..=by + ring {
                for u in bx - ring..=bx + ring {
                    if u < 0 || v < 0 || u >= self.count.0 as i64 || v >= self.count.1 as i64 {
                        continue;
                    }
                    if ring > 1 && (u - bx).abs() < ring && (v - by).abs() < ring {
                        continue;
                    }
                    for bed in &self.buckets[v as usize * self.count.0 + u as usize] {
                        let (dx, dy) = (bed.x.1 - bed.x.0, bed.y.1 - bed.y.0);
                        let len2 = dx * dx + dy * dy;
                        let t = if len2 > 0.0 {
                            (((x - bed.x.0) * dx + (y - bed.y.0) * dy) / len2).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let d = (x - bed.x.0 - t * dx).hypot(y - bed.y.0 - t * dy);
                        let d = (d - bed.floor).max(0.0);
                        let h = bed.base
                            + scale * (bed.z.0 + (bed.z.1 - bed.z.0) * t)
                            + hill * bed.hill * d;
                        if h < best {
                            best = h;
                            base = bed.base;
                        }
                    }
                }
            }
            if best.is_finite() && ring >= 2 {
                break;
            }
        }
        if best.is_finite() {
            (best, base)
        } else {
            (0.0, 0.0)
        }
    }

    /// The height in meters at unit direction `p`, with `old_m` the ground
    /// from before the stroke. Inside the area, the mountains replace the
    /// ground, and at the foot they blend into it.
    fn height_at(&self, p: V3, old_m: f64) -> f64 {
        let (x, y) = self.plane.to_plane(p);
        let s = SIZE_KM / self.area.world_km;
        let foot = self.foot_at(x, y);
        let inside = smoothstep(-0.03 * s, 0.03 * s, foot);
        if inside <= 0.0 {
            return old_m;
        }
        // The mountains rise over the ground where their rivers leave the
        // area. Their height over the low ground of the region has a soft
        // cap near the height setting, or near the relief of the ground
        // from before, if that is higher.
        let (raw, base) = self.raw_with(x, y, self.scale, self.hill);
        // A narrow area has short rivers and too little relief of its own,
        // so its relief rises to the relief of its massifs.
        let top = self.area.height_m;
        let width = self.width_part(x, y);
        let massif = 0.6 * smooth2(x, y, MASSIF_SIZE * s, self.seed ^ SALT_MASSIF)
            + 0.4 * smooth2(x, y, 0.45 * MASSIF_SIZE * s, self.seed ^ SALT_MASSIF ^ 1);
        let target =
            top * (MASSIF_LOW + (MASSIF_TOP - MASSIF_LOW) * (0.5 + 0.5 * massif).clamp(0.0, 1.0));
        let gain = (target / self.peak_at(x, y).max(1.0)).max(1.0);
        let h = (raw - base) * gain * self.foothills(x, y, width);
        let detail = DETAIL * top * fractal_with(p, DETAIL_SIZE * s, self.seed ^ SALT_DETAIL, 4, 2);
        let m = base + h + detail * smoothstep(0.0, 0.3 * top, h);
        let low = self.ground.low_at(x, y);
        let cap = CAP * top.max(self.ground.at(x, y) - low);
        // The cap leaves the ground below the knee as it is, and it bends
        // the ground above it toward the cap, so only the summits come
        // together.
        let knee = KNEE * cap;
        let m = if m > low + knee {
            low + knee + (cap - knee) * ((m - low - knee) / (cap - knee)).tanh()
        } else {
            m
        };
        old_m + (m - old_m) * inside
    }

    /// The level of a texel at unit direction `p` with level `start` from
    /// before the stroke.
    fn level_of(&self, start: u16, p: V3) -> u16 {
        let limits = self.area.limits;
        if !limits.holds(f64::from(start)) {
            return start;
        }
        let m = self.height_at(p, self.elevation.meters(start));
        let level = self.elevation.level(m);
        level.clamp(limits.floor, limits.ceiling.max(limits.floor))
    }

    /// The rectangle of each face that holds the texels of a rectangle of
    /// the plane.
    fn rects_of(&self, map: &Heightmap, r: [f64; 4]) -> [Option<TexelRect>; FACES] {
        let face_size = map.face_size();
        let mut rects: [Option<TexelRect>; FACES] = [None; FACES];
        let steps = 12;
        let (e, nn) = (self.plane.east, self.plane.north);
        for i in 0..=steps {
            for j in 0..=steps {
                let a = r[0] + (r[2] - r[0]) * i as f64 / steps as f64;
                let b = r[1] + (r[3] - r[1]) * j as f64 / steps as f64;
                let p = normalize(add(
                    self.plane.center,
                    add(scale(e, a.tan()), scale(nn, b.tan())),
                ));
                let (face, x, y) = map.texel_of(p);
                let t = TexelRect {
                    x0: x.saturating_sub(2),
                    y0: y.saturating_sub(2),
                    x1: (x + 3).min(face_size),
                    y1: (y + 3).min(face_size),
                };
                rects[face] = Some(match rects[face] {
                    Some(old) => TexelRect::union(old, t),
                    None => t,
                });
            }
        }
        rects
    }

    /// The rectangle of the plane of the whole lattice.
    fn whole(&self) -> [f64; 4] {
        let (x0, y0) = self.origin;
        let (nx, ny) = self.size;
        [
            x0,
            y0,
            x0 + nx as f64 * self.cell,
            y0 + ny as f64 * self.cell,
        ]
    }

    /// The parts of the plane where these mountains differ from `old`, the
    /// mountains of the same area before the last paint. With no `old`, it
    /// is the whole lattice.
    pub fn changes(&self, old: Option<&Mountains>) -> MountainChanges {
        let Some(old) = old.filter(|o| o.cell == self.cell && o.plane.center == self.plane.center)
        else {
            let mut rects = vec![self.whole()];
            if let Some(old) = old {
                rects.push(old.whole());
            }
            return MountainChanges { rects };
        };
        let mark = |m: &Mountains, gi: i64, gj: i64| {
            let (i, j) = (gi - m.first.0, gj - m.first.1);
            if i < 0 || j < 0 || i >= m.size.0 as i64 || j >= m.size.1 as i64 {
                None
            } else {
                let k = j as usize * m.size.0 + i as usize;
                // A point outside the area that is not near it has the
                // ground from before the stroke.
                (m.foot[k] > -0.1 * SIZE_KM / m.area.world_km).then_some(m.marks[k])
            }
        };
        let mut tiles = std::collections::BTreeSet::new();
        for m in [self, old] {
            for j in 0..m.size.1 as i64 {
                for i in 0..m.size.0 as i64 {
                    let (gi, gj) = (m.first.0 + i, m.first.1 + j);
                    if mark(self, gi, gj) != mark(old, gi, gj) {
                        tiles.insert((gi.div_euclid(TILE), gj.div_euclid(TILE)));
                    }
                }
            }
        }
        // The hillsides of a changed bed reach into the next tiles.
        let mut grown = std::collections::BTreeSet::new();
        for &(ti, tj) in &tiles {
            for dj in -1..=1 {
                for di in -1..=1 {
                    grown.insert((ti + di, tj + dj));
                }
            }
        }
        let side = TILE as f64 * self.cell;
        let rects = (grown.into_iter())
            .map(|(ti, tj)| {
                let (x, y) = (ti as f64 * side, tj as f64 * side);
                [x, y, x + side, y + side]
            })
            .collect();
        MountainChanges { rects }
    }

    /// The circles of the erode brushes over the area.
    fn circles(&self) -> Vec<(V3, f64)> {
        vec![(self.middle, self.reach)]
    }
}

/// The erode brushes of circles.
fn brushes_of(circles: &[(V3, f64)]) -> Vec<ErodeBrush> {
    (circles.iter())
        .map(|&(center, radius)| ErodeBrush {
            center,
            radius,
            hardness: 0.85,
            flow: 1.0,
        })
        .collect()
}

impl Heightmap {
    /// Lays mountains on the ground from before the stroke. Call this in a
    /// stroke. Returns the number of texels that changed.
    pub fn mountains(&mut self, mountains: &Mountains) -> usize {
        self.mountain_changes(mountains, &mountains.changes(None))
    }

    /// Lays mountains on the ground from before the stroke, in the parts of
    /// `changes` only. Returns the number of texels that changed.
    pub fn mountain_changes(&mut self, mountains: &Mountains, changes: &MountainChanges) -> usize {
        let mut changed = 0;
        self.mountains_over(mountains, changes, None, &mut changed);
        changed
    }

    /// Lays mountains on `ground`, in the parts of `changes` only. `ground`
    /// holds the ground from before the first stroke of the area, so paint
    /// that is gone puts that ground back. Returns the rectangle of each
    /// face that holds the texels that changed.
    pub fn mountain_changes_over(
        &mut self,
        mountains: &Mountains,
        changes: &MountainChanges,
        ground: &Heightmap,
    ) -> [Option<TexelRect>; FACES] {
        let mut changed = 0;
        self.mountains_over(mountains, changes, Some(ground), &mut changed)
    }

    fn mountains_over(
        &mut self,
        mountains: &Mountains,
        changes: &MountainChanges,
        ground: Option<&Heightmap>,
        changed: &mut usize,
    ) -> [Option<TexelRect>; FACES] {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut touched: [Option<TexelRect>; FACES] = [None; FACES];
        for &r in &changes.rects {
            for (face, rect) in mountains.rects_of(self, r).into_iter().enumerate() {
                let Some(rect) = rect else { continue };
                let rows: Vec<usize> = (rect.y0..rect.y1).collect();
                let chunk = rows.len().div_ceil(threads).max(1);
                let map = &*self;
                let sets: Vec<Vec<(usize, usize, u16)>> = std::thread::scope(|scope| {
                    let handles: Vec<_> = (rows.chunks(chunk))
                        .map(|ys| {
                            scope.spawn(move || {
                                let mut out = Vec::new();
                                for &y in ys {
                                    for x in rect.x0..rect.x1 {
                                        let p = map.texel_dir(face, x, y);
                                        let start = match ground {
                                            Some(g) => g.get(face, x as i64, y as i64),
                                            None => map.level_before(face, x, y),
                                        };
                                        let new = mountains.level_of(start, p);
                                        if new != map.get(face, x as i64, y as i64) {
                                            out.push((x, y, new));
                                        }
                                    }
                                }
                                out
                            })
                        })
                        .collect();
                    handles.into_iter().map(|h| h.join().unwrap()).collect()
                });
                for (x, y, level) in sets.into_iter().flatten() {
                    self.set(face, x, y, level);
                    *changed += 1;
                    let t = TexelRect {
                        x0: x,
                        y0: y,
                        x1: x + 1,
                        y1: y + 1,
                    };
                    touched[face] = Some(match touched[face] {
                        Some(old) => TexelRect::union(old, t),
                        None => t,
                    });
                }
            }
        }
        touched
    }
}

/// The window of the erosion of mountains.
pub fn mountains_window(mountains: &Mountains, face_size: usize) -> Window {
    circle_window(&mountains.circles(), face_size)
}

/// Erodes mountains. `erosion` holds the cells of the ground from before
/// the stroke, in the window of `mountains_window`. The cells take the
/// levels of the mountains, and `MOUNTAINS_ERODE_STEPS` steps cut into
/// them, no lower than the ground from before the stroke. `amount` from 0
/// to 1 sets the rate. Returns the drops from the levels of the mountains.
pub fn erode_mountains(erosion: &mut Erosion, mountains: &Mountains, amount: f64) -> ErodeStep {
    let brushes = brushes_of(&mountains.circles());
    let old: Vec<Cell<u16>> = erosion.levels().iter().map(|&l| Cell::new(l)).collect();
    erosion.lift_cells(&brushes, |i, dir, start| {
        old[i].set(start);
        Some(mountains.level_of(start, dir))
    });
    let lifted = erosion.levels().to_vec();
    if amount > 0.0 {
        let cells = SIZE_KM / mountains.area.world_km / erosion.cell_angle();
        let rate = amount * MOUNTAINS_ERODE_RATE * (cells / 16.0).sqrt();
        erosion.steps(&brushes, rate, MOUNTAINS_ERODE_STEPS);
    }
    let shaped: Vec<u16> = (erosion.levels().iter().zip(&old))
        .map(|(&l, o)| l.max(o.get()))
        .collect();
    erosion.drops_since_to(&lifted, &shaped, &brushes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    fn area(seed: u32) -> MountainArea {
        let ring = (0..24)
            .map(|k| {
                let t = std::f64::consts::TAU * k as f64 / 24.0;
                lonlat_to_dir(6.0 * t.cos(), 2.5 * t.sin())
            })
            .collect();
        MountainArea {
            anchor: lonlat_to_dir(-6.0, 0.0),
            rings: vec![ring],
            height_m: MOUNTAINS_HEIGHT_M,
            world_km: 6371.0,
            seed,
            limits: Limits::default(),
            plateau: 0.0,
            valleys: 0.3,
            variance: 0.6,
        }
    }

    fn lay(seed: u32) -> Vec<u16> {
        let mut map = Heightmap::new(512, Elevation::default().level(200.0));
        let mountains = Mountains::new(area(seed), &map);
        map.begin_stroke();
        map.mountains(&mountains);
        map.end_stroke();
        let n = map.face_size() as i64;
        (0..FACES)
            .flat_map(|f| (0..n * n).map(move |k| (f, k % n, k / n)))
            .map(|(f, x, y)| map.get(f, x, y))
            .collect()
    }

    /// The area of `area`, cut at a longitude.
    fn part(seed: u32, to_lon: f64) -> MountainArea {
        let mut a = area(seed);
        let ring = (0..=24)
            .map(|k| {
                let t = std::f64::consts::TAU * k as f64 / 24.0;
                (6.0 * t.cos(), 2.5 * t.sin())
            })
            .map(|(lon, lat): (f64, f64)| lonlat_to_dir(lon.min(to_lon), lat))
            .collect();
        a.rings = vec![ring];
        a
    }

    #[test]
    fn more_paint_lays_only_the_changes_and_gives_the_last_mountains() {
        for plateau in [0.0, 0.8] {
            paint_in_parts(plateau);
        }
    }

    fn paint_in_parts(plateau: f64) {
        let start = Elevation::default().level(200.0);
        let mut map = Heightmap::new(512, start);
        map.begin_stroke();
        let mut old: Option<Mountains> = None;
        for to in [-2.0, 1.0, 6.0] {
            let area = MountainArea {
                plateau,
                ..part(4, to)
            };
            let m = Mountains::grow(area, &map, old.as_ref());
            let changes = m.changes(old.as_ref());
            map.mountain_changes(&m, &changes);
            old = Some(m);
        }
        map.end_stroke();
        let mut whole = Heightmap::new(512, start);
        let m = old.unwrap();
        whole.begin_stroke();
        whole.mountains(&m);
        whole.end_stroke();
        let n = 512i64;
        for f in 0..FACES {
            for k in 0..n * n {
                assert_eq!(map.get(f, k % n, k / n), whole.get(f, k % n, k / n));
            }
        }
    }

    #[test]
    fn less_paint_over_the_first_ground_puts_the_ground_back() {
        let start = Elevation::default().level(200.0);
        let ground = Heightmap::new(512, start);
        let mut map = ground.snapshot();
        let big = Mountains::grow(part(6, 6.0), &ground, None);
        map.mountain_changes_over(&big, &big.changes(None), &ground);
        let small = Mountains::grow(part(6, -2.0), &ground, Some(&big));
        let touched = map.mountain_changes_over(&small, &small.changes(Some(&big)), &ground);
        assert!(touched.iter().any(Option::is_some));
        let mut whole = ground.snapshot();
        whole.mountain_changes_over(&small, &small.changes(None), &ground);
        let n = 512i64;
        for f in 0..FACES {
            for k in 0..n * n {
                assert_eq!(map.get(f, k % n, k / n), whole.get(f, k % n, k / n));
            }
        }
    }

    #[test]
    fn equal_areas_give_equal_results() {
        assert_eq!(lay(3), lay(3));
    }

    #[test]
    fn the_mountains_only_raise_the_ground() {
        let start = Elevation::default().level(200.0);
        let levels = lay(5);
        assert!(levels.iter().all(|&l| l >= start));
        assert!(levels.iter().any(|&l| l > start + 100));
    }
}
