//! The brush of the Mountains mode, which paints mountains over an area.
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
use std::sync::Arc;

use crate::area::{AreaGrid, Plane, bilinear, chamfer, max_filter};
use crate::cube::{Elevation, FACES};
use crate::erode::{ErodeBrush, ErodeStep, Erosion};
use crate::flow::Window;
use crate::heightmap::{Heightmap, Limits, TexelRect, hash, noise3x};
use crate::islands::fractal_with;
use crate::line::{smoothstep, unit};
use crate::margin::circle_window;
use crate::math::{V3, add, angle, normalize, scale};
use crate::par;
use crate::particles::RunWater;

mod faults;
mod strata;
mod water;

use faults::{Divide, Faults, Frame};
pub use strata::MountainRock;
use strata::{Lattice, Strata};
use water::Carved;
pub use water::MountainWater;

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
/// How much the roughed-out ground raises the weights of the flood, for a
/// height of the relief setting, so the rivers run down the rough shape.
const DOWNHILL: f64 = 0.4;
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
/// The half-width of the floor of a valley is `FLOOR` node spacings times
/// `FLOOR_MOST` minus 1 at `FLOOR_FULL` drained nodes. It grows with the
/// drainage area to the power of `FLOOR_GROWTH`, up to `FLOOR_LAST` times
/// that area.
const FLOOR: (f64, f64) = (0.1, 0.3);
const FLOOR_MOST: (f64, f64) = (4.0, 12.0);
const FLOOR_FULL: f64 = 3000.0;
const FLOOR_GROWTH: f64 = 0.35;
const FLOOR_LAST: f64 = 1.5;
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

/// The room for the foot outside the painted edge, in `SIZE_KM`.
const FOOT_ROOM: f64 = 0.1;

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

/// The depth of an area at a place is the largest distance to the foot
/// within `DEPTH_REACH` of it, in `SIZE_KM`, on blocks of `DEPTH_BLOCK`.
const DEPTH_REACH: f64 = 2.6;
const DEPTH_BLOCK: f64 = 0.1;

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
/// The highest relief over the roughed-out ground, as a part of the distance
/// from the roughed-out ground to the top of the elevation range.
const MOST_RELIEF: f64 = 0.98;
/// The radius of the mean of the roughed-out ground, in `SIZE_KM`.
const ROUGH: f64 = 0.1;
/// The drainage areas, in lattice cells, from which a river starts to cut
/// down toward the ground at its outlet, and at which it reaches it.
const GORGE: (f64, f64) = (200.0, 2000.0);
/// The distance upstream over which the cut of a river fades where the
/// ground does not rise under it, and the width of the walls of a cut
/// beside the floor of its valley, in `SIZE_KM`.
const GORGE_REACH: f64 = 0.4;
const GORGE_WALL: f64 = 0.025;

/// The relief of the mountains over the roughed-out ground `rest_m`: the
/// relief setting `relief_m`, so that the peaks stay below the top `top_m`
/// of the elevation range.
fn relief_of(relief_m: f64, top_m: f64, rest_m: f64) -> f64 {
    relief_m.min(most_relief(top_m, rest_m))
}

fn most_relief(top_m: f64, rest_m: f64) -> f64 {
    (MOST_RELIEF * (top_m - rest_m)).max(0.0)
}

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
    /// The ground that the user roughed out: the mean ground within
    /// `ROUGH`, without the small shapes.
    rough: Vec<f64>,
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
        // The places of the samples around a place.
        let circle = |rings: &[(f64, usize)], radius: f64, turn: f64| -> Vec<(f64, f64)> {
            (rings.iter())
                .flat_map(|&(ring, n)| {
                    (0..n).map(move |k| {
                        let a = std::f64::consts::TAU * (k as f64 + turn * ring) / n as f64;
                        (ring * radius * a.cos(), ring * radius * a.sin())
                    })
                })
                .collect()
        };
        let mean_rings = [(0.0, 1), (0.5, 6), (1.0, 12)];
        let broad = circle(&mean_rings, radius, 0.0);
        let near = circle(&mean_rings, ROUGH * s, 0.0);
        let around = circle(&[(0.0, 1), (0.35, 8), (0.7, 12), (1.0, 18)], LOW * s, 0.5);
        let cells: Vec<[f64; 3]> = par::cells(size.0 * size.1, |k| {
            let (x, y) = (
                (first.0 + (k % size.0) as i64) as f64 * step,
                (first.1 + (k / size.0) as i64) as f64 * step,
            );
            let meters = |&(dx, dy): &(f64, f64)| {
                let (face, tx, ty) = map.texel_of(plane.dir_at(x + dx, y + dy));
                elevation.meters(map.level_before(face, tx, ty))
            };
            let mean = |places: &[(f64, f64)]| {
                places.iter().map(meters).sum::<f64>() / places.len() as f64
            };
            let least = (around.iter()).fold(f64::INFINITY, |m, at| m.min(meters(at).max(0.0)));
            [mean(&broad), least, mean(&near)]
        });
        let [meters, low, rough] = [0, 1, 2].map(|k| cells.iter().map(|c| c[k]).collect());
        Ground {
            step,
            first,
            size,
            meters,
            low,
            rough,
        }
    }

    fn at(&self, x: f64, y: f64) -> f64 {
        self.sample(&self.meters, x, y)
    }

    fn low_at(&self, x: f64, y: f64) -> f64 {
        self.sample(&self.low, x, y)
    }

    fn rough_at(&self, x: f64, y: f64) -> f64 {
        self.sample(&self.rough, x, y)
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
const TROUGH_DEPTH: f64 = 0.32;
/// The weight of a fault in the flood, and the weight of the uneven ground
/// beside it and its size, in `SIZE_KM`. The side streams join there.
const FAULT_DEPTH: f64 = 1.5;
const FAULT_UNEVEN: (f64, f64) = (1.0, 0.12);
/// The shift of the edges of a fault, in `SIZE_KM`.
const FAULT_ROUGH: f64 = 0.03;
/// The change of the uplift between the two sides of a fault.
const FAULT_STEP: f64 = 0.4;
/// How much gentler the bed of a large river is on the crushed rock of a
/// fault, and how much wider its floor. The river is large between these
/// numbers of drained nodes. A long valley counts as a fault of the strength
/// `TROUGH_CRUSHED`.
const CRUSHED_BED: f64 = 0.6;
const CRUSHED_FLOOR: f64 = 0.6;
const CRUSHED_FROM: (f64, f64) = (20.0, 150.0);
const TROUGH_CRUSHED: f64 = 0.4;
/// The weight of the main divide in the flood, so the rivers of the two sides
/// meet there, the change of the uplift near it, and the size of its open
/// parts, in `SIZE_KM`.
const DIVIDE_WALL: f64 = 4.0;
const DIVIDE_HIGH: f64 = 0.35;
const DIVIDE_OPEN: f64 = 0.7;
const SALT_DIVIDE: u32 = 0x64_6977;
/// The pull of a low basin between which the faults and the divide fade out.
const FADE_AT_BASIN: (f64, f64) = (0.0, 0.3);
const SALT_UNEVEN: u32 = 0x66_6c75;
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
/// The width of the margin of a plateau as a part of the depth of the
/// area, at a setting of 0 and of 1. The margin is the lesser of the two
/// widths.
const PLATEAU_SHARE: (f64, f64) = (1.0, 0.35);
const SINK_SPACING: f64 = 1.2;
const PLATEAU_EDGE: f64 = 0.5;
const PLATEAU_LEVEL: f64 = 0.75;
const INNER_SLOPE: f64 = 0.5;
const INNER_HILL: f64 = 0.6;
const INNER_FLOOR: f64 = 1.5;
/// The low basins between the ranges: seeded outlets inside the area at
/// the ground from before. The places that can hold an outlet are on a
/// grid of the first spacing. The outlets are about a part
/// `BASIN_SPACE_SHARE` of the depth apart, within the two spacings, and
/// there are fewer at a lower setting. An outlet is `BASIN_INSET` inside
/// the foot at least. The sizes are in `SIZE_KM`.
const BASIN_SPACE: (f64, f64) = (0.15, 0.5);
const BASIN_SPACE_SHARE: f64 = 0.6;
const BASIN_SHARE: f64 = 0.6;
const BASIN_INSET: f64 = 0.1;
/// The pull of the flood toward a low basin: it lowers the weights by up to
/// `BASIN_PULL` within a reach of `BASIN_REACH` times the spacing of the
/// outlets. The reach is `BASIN_ASPECT` times longer along the edge of the
/// area, turned by up to `BASIN_TURN`, so the basins are long and lie
/// about along the range.
const BASIN_PULL: f64 = 0.7;
const BASIN_REACH: f64 = 0.6;
const BASIN_ASPECT: f64 = 2.5;
/// The largest seeded turn of a basin from the edge, in radians.
const BASIN_TURN: f64 = 0.6;
/// The rivers of a low basin: the exponent of the drainage area in the
/// slope of their beds is larger by `BASIN_CONCAVITY`, so the large rivers
/// cross a nearly flat fill and the small ones climb steeply into the
/// ranges. Their beds are steeper by `BASIN_UPLIFT`, so the ranges keep
/// their height, and their valley floors are wider by `BASIN_FLOOR`.
/// Beside a floor, a fan rises gently into the hillsides over `BASIN_FAN`
/// times the half-width of the floor.
const BASIN_CONCAVITY: f64 = 0.4;
const BASIN_UPLIFT: f64 = 2.0;
const BASIN_FLOOR: f64 = 4.0;
const BASIN_FAN: f64 = 0.7;
const SALT_BASIN: u32 = 0x62_736e;
const SALT_TROUGH: u32 = 0x74_7267;
const SALT_SINK: u32 = 0x73_6e6b;

/// The mean within `reach` cells along each axis of a grid.
fn box_blur(v: &[f64], nx: usize, ny: usize, reach: usize) -> Vec<f64> {
    let window = |c: usize, len: usize| (c.saturating_sub(reach), (c + reach).min(len - 1));
    let mut rows = vec![0.0; v.len()];
    par::rows(&mut rows, nx, |j, row| {
        let v = &v[j * nx..][..nx];
        for (i, out) in row.iter_mut().enumerate() {
            let (a, b) = window(i, nx);
            *out = v[a..=b].iter().sum::<f64>() / (b - a + 1) as f64;
        }
    });
    let mut out = vec![0.0; v.len()];
    par::rows(&mut out, nx, |j, row| {
        let (a, b) = window(j, ny);
        for q in a..=b {
            for (sum, value) in row.iter_mut().zip(&rows[q * nx..][..nx]) {
                *sum += value;
            }
        }
        for sum in row {
            *sum /= (b - a + 1) as f64;
        }
    });
    out
}

/// The largest value of `foot` within `DEPTH_REACH` of each lattice point,
/// from the largest value in each block, between the middles of the
/// blocks.
fn depth_of(foot: &[f64], nx: usize, ny: usize, cell: f64, s: f64) -> Vec<f64> {
    let b = ((DEPTH_BLOCK * s / cell).round() as usize).max(1);
    let (mx, my) = (nx.div_ceil(b), ny.div_ceil(b));
    let mut coarse = vec![f64::MIN; mx * my];
    for (k, &f) in foot.iter().enumerate() {
        let c = (k / nx / b) * mx + (k % nx) / b;
        coarse[c] = coarse[c].max(f);
    }
    let reach = (DEPTH_REACH * s / (b as f64 * cell)).ceil() as usize;
    let coarse = max_filter(&coarse, mx, my, reach);
    let axis = |v: usize, m: usize| {
        let f = ((v as f64 + 0.5) / b as f64 - 0.5).clamp(0.0, (m - 1) as f64);
        let i = (f as usize).min(m.saturating_sub(2));
        (i, (i + 1).min(m - 1), f - i as f64)
    };
    par::cells(foot.len(), |k| {
        let (i0, i1, tx) = axis(k % nx, mx);
        let (j0, j1, ty) = axis(k / nx, my);
        let at = |i: usize, j: usize| coarse[j * mx + i];
        let a = at(i0, j0) + (at(i1, j0) - at(i0, j0)) * tx;
        let c = at(i0, j1) + (at(i1, j1) - at(i0, j1)) * tx;
        a + (c - a) * ty
    })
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
    /// The relief of the highest peaks over the ground where their rivers
    /// leave the area, in meters.
    pub height_m: f64,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    pub seed: u32,
    pub limits: Limits,
    /// How much of the interior of a wide area drains into inner basins
    /// at a plateau, from 0 to 1. At 0, all rivers run to the edge.
    pub plateau: f64,
    /// How many low basins break the area into separate ranges, from 0 to
    /// 1. At 0, all rivers run to the edge.
    pub basins: f64,
    /// How wide and deep the large valleys are, from 0 to 1. At 0, the
    /// valleys are narrow, and at 1 the large ones have wide floors and
    /// cut deep into the range.
    pub valleys: f64,
    /// How much the large rivers and their basins differ in size, from 0
    /// to 1. At 0, the basins along the edge have about the same size.
    pub variance: f64,
    /// How much of the main divide is closed, from 0 to 1. No large river
    /// crosses a closed part, and the range is higher near the divide.
    pub divide: f64,
    /// The rock that the mountains lay and follow. `None`: they do nothing
    /// with the rock.
    pub rock: Option<MountainRock>,
    /// The particles of water that cut the valleys. `None`: the network alone
    /// shapes the mountains.
    pub water: Option<MountainWater>,
}

/// One piece of a river: a straight bed from one node to the node below
/// it, in plane coordinates, with the heights of its ends in meters.
#[derive(Clone, Copy, Debug)]
struct Bed {
    x: (f64, f64),
    y: (f64, f64),
    z: (f64, f64),
    /// The height of the outlet of the river over the roughed-out ground, in
    /// meters: the height of an inner basin over the low ground of the
    /// region, and 0 for a river that leaves the area.
    lift: f64,
    /// The depth of the cut of the river below the roughed-out ground at
    /// each end, in meters.
    cut: (f64, f64),
    /// The slope of the hillsides from the bed, as a part of the slope of
    /// the hillsides.
    hill: f64,
    /// The half-width of the floor of the valley, in radians.
    floor: f64,
    /// The width of the fan beside the floor, in radians, over which the
    /// hillside rises from flat to its full slope.
    fan: f64,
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
    floors: Vec<f64>,
    cell: f64,
    size: (usize, usize),
    /// The distance of each lattice point to the foot, in radians. It is
    /// negative outside the area.
    foot: Vec<f64>,
    /// The half-width of the area near each lattice point, in radians.
    half: Vec<f64>,
    /// The highest relief near each point of a grid with a step of
    /// `PEAK_STEP` lattice cells, in meters, the index of its first point
    /// on the grid of the anchor, and the size of the grid.
    peak: Vec<f64>,
    peak_first: (i64, i64),
    peak_size: (usize, usize),
    /// The pull of the flood toward the low basins at each lattice point,
    /// from 0 to 1. It is 1 at the outlet of a basin.
    basin_pull: Vec<f64>,
    /// The beds in buckets of `BUCKET` cells.
    buckets: Vec<Vec<Bed>>,
    bounds: Vec<Bounds>,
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
    /// The rock that the mountains follow. `None`: they do not read the rock.
    strata: Option<Strata>,
    /// The ground from the particles. `None`: there are no particles.
    carved: Option<Carved>,
    /// The middle of the area and the largest angle from it to the area.
    middle: V3,
    reach: f64,
}

/// The limits of the beds of one bucket. They give the least height that
/// the beds can give at a place, so a place skips the buckets above the
/// height that it already has.
#[derive(Clone, Copy, Debug)]
struct Bounds {
    /// The rectangle around the beds.
    x: (f64, f64),
    y: (f64, f64),
    /// The least river height, the least lift, and the deepest cut.
    z: f64,
    lift: f64,
    cut: f64,
    /// The widest floor, the widest fan, and the gentlest hillside.
    floor: f64,
    fan: f64,
    hill: f64,
}

impl Bounds {
    fn new(beds: &[Bed]) -> Bounds {
        let none = (f64::INFINITY, f64::NEG_INFINITY);
        let mut b = Bounds {
            x: none,
            y: none,
            z: f64::INFINITY,
            lift: f64::INFINITY,
            cut: 0.0,
            floor: 0.0,
            fan: 0.0,
            hill: f64::INFINITY,
        };
        let around = |r: (f64, f64), v: (f64, f64)| (r.0.min(v.0).min(v.1), r.1.max(v.0).max(v.1));
        for bed in beds {
            b.x = around(b.x, bed.x);
            b.y = around(b.y, bed.y);
            b.z = b.z.min(bed.z.0).min(bed.z.1);
            b.lift = b.lift.min(bed.lift);
            b.cut = b.cut.max(bed.cut.0).max(bed.cut.1);
            b.floor = b.floor.max(bed.floor);
            b.fan = b.fan.max(bed.fan);
            b.hill = b.hill.min(bed.hill);
        }
        b
    }

    /// A height in meters below each height that the beds give at a place,
    /// as `Mountains::relief_with` computes them. Infinite: there are no
    /// beds.
    fn least(&self, at: (f64, f64), scale: f64, hill: f64, wall: f64, part: Option<f64>) -> f64 {
        let out = |v: f64, r: (f64, f64)| (r.0 - v).max(v - r.1).max(0.0);
        if self.x.0 > self.x.1 {
            return f64::INFINITY;
        }
        // The part and the room of 1 mm are larger than the rounding.
        let d = out(at.0, self.x).hypot(out(at.1, self.y)) * (1.0 - 1e-9);
        let d = (d - self.floor).max(0.0);
        let rise = if d > 0.0 { d * d / (d + self.fan) } else { 0.0 };
        let h = self.lift + scale * self.z + hill * self.hill * rise;
        let h = match part {
            Some(part) => part * h - self.cut * (1.0 - smoothstep(0.0, wall, rise)),
            None => h,
        };
        h - 1e-3
    }
}

/// Smooth noise at a place of the plane, from about -1 to 1.
fn smooth2(x: f64, y: f64, size: f64, seed: u32) -> f64 {
    noise3x([x / size, y / size, 0.37], seed)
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
        Mountains::grow_until(area, map, old, None, &|| false).expect("the mountains do not stop")
    }

    /// Grows the mountains, as `grow` does, so that they follow the rock.
    /// `Mountains::rock` gives the rock of the result.
    pub fn with_rock(
        area: MountainArea,
        map: &Heightmap,
        old: Option<&Mountains>,
        rock: MountainRock,
    ) -> Mountains {
        Mountains::grow_with(area, map, old, Some(rock), None, &|| false)
            .expect("the mountains do not stop")
    }

    /// Grows the mountains, as `grow` does, and stops when `stop` returns
    /// true. `stop` is called between the steps of the work. Mountains that
    /// stop are `None`. `device` runs the water of the particles. Without it, the
    /// CPU runs the water, and the mountains are equal.
    pub fn grow_until(
        area: MountainArea,
        map: &Heightmap,
        old: Option<&Mountains>,
        device: Option<Arc<dyn RunWater>>,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<Mountains> {
        let rock = area.rock;
        Mountains::grow_with(area, map, old, rock, device, stop)
    }

    fn grow_with(
        area: MountainArea,
        map: &Heightmap,
        old: Option<&Mountains>,
        rock: Option<MountainRock>,
        device: Option<Arc<dyn RunWater>>,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<Mountains> {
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
        // The lattice over the area, with room for the foot outside it and
        // for the smoothing of the half-width and the peak relief near the
        // foot, so the size of the lattice does not change them. The lattice
        // points are on a grid fixed to the anchor.
        let pad = (FOOT_ROOM + 0.5 * FULL_WIDTH) * s;
        let texel = std::f64::consts::FRAC_PI_2 / map.face_size() as f64;
        let grid = AreaGrid::new(plane, &area.rings, pad, |[x0, y0, x1, y1]| {
            let mut cell = (NODE * s).max(texel);
            while ((x1 - x0 + 2.0 * pad) / cell).ceil() * ((y1 - y0 + 2.0 * pad) / cell).ceil()
                > MOST_NODES as f64
            {
                cell *= 2.0;
            }
            cell
        });
        let AreaGrid {
            origin: (x0, y0),
            first,
            cell,
            size: (nx, ny),
            end: (x1, y1),
            signed,
            ..
        } = grid;
        let n = nx * ny;
        // The ground from before: the broad ground, the low ground, and the
        // roughed-out ground around each place.
        let ground = Ground::new(map, plane, (x0, y0, x1, y1), cell, s);
        let foot = par::cells(n, |k| {
            let (x, y) = (x0 + (k % nx) as f64 * cell, y0 + (k / nx) as f64 * cell);
            let wobble = WOBBLE
                * s
                * (0.65 * smooth2(x, y, WOBBLE_SIZE * s, seed ^ SALT_WOBBLE)
                    + 0.35 * smooth2(x, y, 0.35 * WOBBLE_SIZE * s, seed ^ SALT_WOBBLE ^ 1));
            signed[k] + wobble
        });

        if stop() {
            return None;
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

        let strata = rock.map(|rock| {
            let lattice = Lattice {
                plane,
                origin: (x0, y0),
                cell,
                size: (nx, ny),
                foot: &foot,
                half: &half,
                ground: &ground,
            };
            Strata::new(rock, &area, map, seed, &lattice)
        });

        // The nodes, moved from the lattice points.
        let pos: Vec<(f64, f64)> = par::cells(n, |k| {
            let (i, j) = (k % nx, k / nx);
            let (gi, gj) = (first.0 + i as i64, first.1 + j as i64);
            let h = hash(gi as u32, gj as u32, seed, SALT_NET);
            let ju = (2.0 * unit(h) - 1.0) * JITTER;
            let jv = (2.0 * unit(hash(h, 1, 0, 0)) - 1.0) * JITTER;
            (x0 + (i as f64 + ju) * cell, y0 + (j as f64 + jv) * cell)
        });
        if stop() {
            return None;
        }
        let depth = depth_of(&foot, nx, ny, cell, s);
        // The low basins between the ranges: seeded outlets inside the foot,
        // each with a long pull along the edge.
        let basins = area.basins.clamp(0.0, 1.0);
        let mut low_sink = vec![false; n];
        let mut basin_pull = vec![0.0; n];
        if basins > 0.0 {
            let step = BASIN_SPACE.0 * s;
            let (g0, g1) = ((x0 / step).floor() as i64, (y0 / step).floor() as i64);
            let (h0, h1) = ((x1 / step).ceil() as i64, (y1 / step).ceil() as i64);
            for gj in g1..=h1 {
                for gi in g0..=h0 {
                    let h = hash(gi as u32, gj as u32, seed, SALT_BASIN);
                    let px = (gi as f64 + 0.15 + 0.7 * unit(h)) * step;
                    let py = (gj as f64 + 0.15 + 0.7 * unit(hash(h, 1, 0, 0))) * step;
                    let (i, j) = (((px - x0) / cell).round(), ((py - y0) / cell).round());
                    if i < 1.0 || j < 1.0 || i >= (nx - 1) as f64 || j >= (ny - 1) as f64 {
                        continue;
                    }
                    let (i, j) = (i as usize, j as usize);
                    let k = j * nx + i;
                    let space =
                        (BASIN_SPACE_SHARE * depth[k]).clamp(BASIN_SPACE.0 * s, BASIN_SPACE.1 * s);
                    let share = BASIN_SHARE * basins * (step / space).powi(2);
                    if foot[k] <= BASIN_INSET * s || unit(hash(h, 2, 0, 0)) >= share {
                        continue;
                    }
                    low_sink[k] = true;
                    // The edge runs across the slope of the distance to the
                    // foot.
                    let (gx, gy) = (foot[k + 1] - foot[k - 1], foot[k + nx] - foot[k - nx]);
                    let g = gx.hypot(gy);
                    let edge = if g > 0.0 { gx.atan2(-gy) } else { 0.0 };
                    let turn = BASIN_TURN * (2.0 * unit(hash(h, 3, 0, 0)) - 1.0);
                    let (ay, ax) = (edge + turn).sin_cos();
                    let reach = BASIN_REACH * space;
                    let r = (BASIN_ASPECT * reach / cell).ceil() as i64;
                    let (ci, cj) = (i as i64, j as i64);
                    for qj in (cj - r).max(0)..=(cj + r).min(ny as i64 - 1) {
                        for qi in (ci - r).max(0)..=(ci + r).min(nx as i64 - 1) {
                            let (dx, dy) = ((qi - ci) as f64 * cell, (qj - cj) as f64 * cell);
                            let along = dx * ax + dy * ay;
                            let across = dy * ax - dx * ay;
                            let d = (along / BASIN_ASPECT).hypot(across);
                            let q = qj as usize * nx + qi as usize;
                            basin_pull[q] = f64::max(basin_pull[q], 1.0 - d / reach);
                        }
                    }
                }
            }
        }
        let drain: Vec<f64> = (0..n)
            .map(|k| if low_sink[k] { 0.0 } else { foot[k] })
            .collect();
        let outlet: Vec<bool> = drain.iter().map(|&f| f <= 0.0).collect();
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
                + 0.15 * smooth2(x, y, 0.9 * s, seed ^ SALT_TROUGH ^ 3)
                + 0.06 * smooth2(x, y, 0.5 * s, seed ^ SALT_TROUGH ^ 2))
                * s;
            let on = smoothstep(
                0.15,
                0.35,
                smooth2(x, y, TROUGH_PATCH * s, seed ^ SALT_TROUGH),
            );
            let room = smoothstep(at + 0.1 * s, at + 0.25 * s, wide[k]);
            let x2 = ((foot[k] - at) / (TROUGH_HALF * s)).powi(2);
            on * room * (-x2).exp()
        };
        let long_valley = par::cells(n, |k| trough(k, pos[k].0, pos[k].1));
        // The faults and the main divide, with rough edges.
        let frame = Frame {
            origin: (x0, y0),
            cell,
            size: (nx, ny),
            s,
        };
        let faults = Faults::new(&foot, frame, seed);
        let rough = |k: usize, values: &[f64]| {
            let (x, y) = pos[k];
            let by =
                |salt: u32| FAULT_ROUGH * s * smooth2(x, y, 0.12 * s, seed ^ SALT_TROUGH ^ salt);
            frame.sample(values, x + by(12), y + by(13))
        };
        // The faults and the divide fade out toward the low basins, so the
        // basins stay open.
        let far = par::cells(n, |k| {
            1.0 - smoothstep(FADE_AT_BASIN.0, FADE_AT_BASIN.1, basin_pull[k])
        });
        let fault = par::cells(n, |k| far[k] * rough(k, &faults.strong));
        let block = par::cells(n, |k| far[k] * rough(k, &faults.rise));
        let crushed = par::cells(n, |k| fault[k].max(TROUGH_CRUSHED * long_valley[k]));
        // The divide is closed along a part of its length, and rivers cross
        // it in the rest.
        let divide = area.divide.clamp(0.0, 1.0);
        let main_divide = (divide > 0.0).then(|| Divide::new(&foot, &faults.strong, frame, seed));
        let wall = par::cells(n, |k| {
            let Some(main) = &main_divide else {
                return 0.0;
            };
            let (x, y) = pos[k];
            let open = 0.5 + 0.9 * smooth2(x, y, DIVIDE_OPEN * s, seed ^ SALT_DIVIDE);
            far[k] * main.line[k] * smoothstep(open - 0.1, open + 0.1, 2.0 * divide - 0.45)
        });
        let core = par::cells(n, |k| {
            let main = main_divide.as_ref();
            main.map_or(0.0, |main| frame.sample(&main.core, pos[k].0, pos[k].1))
        });
        // The inner basins of a plateau: seeded outlets far inside the edge.
        // The margin is narrower in a narrow area.
        let p = area.plateau.clamp(0.0, 1.0);
        let fixed = (PLATEAU_MARGIN.0 + (PLATEAU_MARGIN.1 - PLATEAU_MARGIN.0) * p) * s;
        let share = PLATEAU_SHARE.0 + (PLATEAU_SHARE.1 - PLATEAU_SHARE.0) * p;
        let margin: Vec<f64> = depth.iter().map(|&d| fixed.min(share * d)).collect();
        // The high zone of the plateau, with an uneven edge and bays.
        let high: Vec<bool> = par::cells(n, |k| {
            let (x, y) = (x0 + (k % nx) as f64 * cell, y0 + (k / nx) as f64 * cell);
            let uneven = (margin[k] / (PLATEAU_MARGIN.1 * s)).min(1.0);
            let edge = margin[k]
                + PLATEAU_EDGE
                    * s
                    * uneven
                    * (0.7 * smooth2(x, y, 0.8 * s, seed ^ SALT_SINK ^ 2)
                        + 0.3 * smooth2(x, y, 0.25 * s, seed ^ SALT_SINK ^ 3));
            area.plateau > 0.0 && !outlet[k] && foot[k] > edge
        });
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
            // A part of the high zone with no seeded basin drains into its
            // deepest point.
            let mut seen = vec![false; n];
            for start in 0..n {
                if !high[start] || seen[start] {
                    continue;
                }
                seen[start] = true;
                let mut stack = vec![start];
                let (mut deepest, mut has_sink) = (start, false);
                while let Some(k) = stack.pop() {
                    has_sink |= sink[k];
                    if foot[k] > foot[deepest] {
                        deepest = k;
                    }
                    let (i, j) = ((k % nx) as i64, (k / nx) as i64);
                    for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let (x, y) = (i + di, j + dj);
                        if x < 0 || y < 0 || x >= nx as i64 || y >= ny as i64 {
                            continue;
                        }
                        let q = y as usize * nx + x as usize;
                        if high[q] && !seen[q] {
                            seen[q] = true;
                            stack.push(q);
                        }
                    }
                }
                if !has_sink {
                    sink[deepest] = true;
                }
            }
        }
        if stop() {
            return None;
        }
        let weight: Vec<f64> = par::cells(n, |k| {
            let (x, y) = pos[k];
            if low_sink[k] {
                return -BASIN_PULL;
            }
            if outlet[k] {
                return foot[k] / s + DOWNHILL * ground.rough_at(x, y) / area.height_m;
            }
            if sink[k] {
                return PULL * margin[k] / s;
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
            let (hard, valleys) =
                (strata.as_ref()).map_or((0.0, 1.0), |strata| strata.flood_at(k, foot[k], half[k]));
            let f = fault[k].min(1.0);
            let (uneven, size) = FAULT_UNEVEN;
            let uneven = uneven * 4.0 * f * (1.0 - f) * smooth2(x, y, size * s, seed ^ SALT_UNEVEN);
            let low = (TROUGH_DEPTH * long_valley[k] * valleys).max(FAULT_DEPTH * fault[k]);
            DIVIDE_WALL * wall[k] - (1.0 - wall[k]) * low + uneven
                - grain
                - BASIN_PULL * basin_pull[k]
                + hard
                + pull * foot[k] / s
                + DOWNHILL * ground.rough_at(x, y) / area.height_m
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
        });

        // The flood: from the outlets, the node of the least weight next to
        // the flooded nodes drains into the node that reached it first.
        // A node far from the change keeps the river of `old`.
        let old = old.filter(|o| {
            o.cell == cell
                && o.plane.center == plane.center
                && o.strata.as_ref().map(|strata| strata.spec) == rock
        });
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
                        (old.basin_pull[ko] - basin_pull[k]).abs() > 0.01
                            || (old.foot[ko] - foot[k]).abs() > 0.25 * cell
                            || (old.foot[ko] <= 0.0 || old.basin_pull[ko] >= 1.0) != outlet[k]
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
            if stop() {
                return None;
            }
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
        if stop() {
            return None;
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
        // The ground at the outlet of each river, where the river leaves
        // the area.
        let point_m = |x: f64, y: f64| {
            let (face, i, j) = map.texel_of(plane.dir_at(x, y));
            map.elevation().meters(map.level_before(face, i, j))
        };
        let height_m = area.height_m;
        let uplift = |k: usize, base: f64| {
            let (x, y) = pos[k];
            // High ground from before raises the mountains, so a range that
            // is already there keeps its broad shape.
            let relief = (ground.at(x, y) - base).max(0.0);
            (1.0 + HIGH * smooth2(x, y, HIGH_SIZE * s, seed ^ SALT_HIGH)).max(0.2)
                * (1.0 + 0.2 * smooth2(x, y, 0.8 * s, seed ^ SALT_HIGH ^ 1))
                * (1.0 + RELIEF * relief / height_m)
                * (1.0 + FAULT_STEP * block[k])
                * (1.0 + DIVIDE_HIGH * divide * core[k])
        };
        // The heights rise from the outlets up the rivers. A kept node keeps
        // its old height, but it is not below the node that it drains into.
        let mut starts = vec![0usize; n + 1];
        for &d in down.iter().filter(|&&d| d != usize::MAX) {
            starts[d + 1] += 1;
        }
        for k in 0..n {
            starts[k + 1] += starts[k];
        }
        let mut ups = vec![0usize; starts[n]];
        let mut next = starts.clone();
        for (k, &d) in down.iter().enumerate().filter(|&(_, &d)| d != usize::MAX) {
            ups[next[d]] = k;
            next[d] += 1;
        }
        let mut order: Vec<usize> = (0..n).filter(|&k| down[k] == usize::MAX).collect();
        let mut at = 0;
        while at < order.len() {
            let k = order[at];
            at += 1;
            order.extend_from_slice(&ups[starts[k]..starts[k + 1]]);
        }
        // The ground at the outlet of each river, and whether the river
        // ends in an inner basin of a plateau or in a low basin.
        let mut base = vec![0.0; n];
        let mut inner = vec![false; n];
        let mut low = vec![false; n];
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
                    low[k] = low_sink[k];
                }
                let (gi, gj) = (first.0 + (k % nx) as i64, first.1 + (k / nx) as i64);
                let u = unit(hash(gi as u32, gj as u32, seed, SALT_SIZE));
                size[k] = 1.0 + variance * SIZE_CHANGE * (2.0 * u - 1.0);
            } else {
                base[k] = base[down[k]];
                size[k] = size[down[k]];
                inner[k] = inner[down[k]];
                low[k] = low[down[k]];
            }
        }
        // A large river cuts down toward the ground at its outlet, so it
        // crosses a high front in a gorge. Upstream, the cut grows where the
        // ground rises under the river and fades where it does not, so the
        // river climbs back to the ground behind the front. The depth of the
        // cut grows with the drainage area.
        let mut depth = vec![0.0; n];
        for &k in &order {
            let d = down[k];
            if d == usize::MAX || inner[k] {
                continue;
            }
            let (here, there) = (
                ground.rough_at(pos[k].0, pos[k].1),
                ground.rough_at(pos[d].0, pos[d].1),
            );
            let len = (pos[k].0 - pos[d].0).hypot(pos[k].1 - pos[d].1);
            let kept = (depth[d] + (here - there).max(0.0)) * (-len / (GORGE_REACH * s)).exp();
            depth[k] = kept.min((here - base[k]).max(0.0));
        }
        let cut: Vec<f64> = (0..n)
            .map(|k| smoothstep(GORGE.0, GORGE.1, area_of[k]) * depth[k])
            .collect();
        let climb = par::cells(n, |k| {
            let d = down[k];
            if d == usize::MAX || outlet[k] || kept[k].is_some() {
                return 0.0;
            }
            let (px, py) = pos[k];
            let (qx, qy) = pos[d];
            let len = (px - qx).hypot(py - qy) * m_per_rad;
            let gentle = if inner[k] { INNER_SLOPE } else { 1.0 } * size[k].powf(-SIZE_SLOPE);
            let (steep, bend) = if low[k] {
                (BASIN_UPLIFT, concavity + BASIN_CONCAVITY)
            } else {
                (1.0, concavity)
            };
            let slope = HEAD_SLOPE
                * gentle
                * steep
                * uplift(k, base[k])
                * (area_of[k] / CHANNEL).max(1.0).powf(-bend);
            let rock = strata.as_ref().map_or(1.0, |strata| {
                Strata::steeper(strata.hard[k], strata.spec.climb)
            });
            // The crushed rock wears down fast, so its rivers stay low far
            // into the range.
            let (from, full) = CRUSHED_FROM;
            let large = smoothstep(from.ln(), full.ln(), area_of[k].ln());
            slope * len * rock * (1.0 - CRUSHED_BED * crushed[k] * large)
        });
        let mut z = vec![0.0; n];
        for &k in &order {
            let d = down[k];
            if d == usize::MAX || outlet[k] {
                continue;
            }
            z[k] = match (kept[k], old) {
                (Some(ko), Some(old)) => old.z[ko].max(z[d] + 1.0),
                _ => z[d] + climb[k],
            };
        }

        if stop() {
            return None;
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
        let lift = |k: usize| {
            if inner[k] {
                base[k] - ground.low_at(pos[k].0, pos[k].1)
            } else {
                0.0
            }
        };
        let mut put = |bed: Bed| {
            let bx = ((0.5 * (bed.x.0 + bed.x.1) - origin.0) / bucket)
                .floor()
                .max(0.0) as usize;
            let by = ((0.5 * (bed.y.0 + bed.y.1) - origin.1) / bucket)
                .floor()
                .max(0.0) as usize;
            buckets[by.min(count.1 - 1) * count.0 + bx.min(count.0 - 1)].push(bed);
        };
        // A kept node keeps its old floor.
        let floors = par::cells(n, |k| {
            if let (Some(ko), Some(old)) = (kept[k], old) {
                return old.floors[ko];
            }
            if low[k] {
                let roots = (area_of[k] / CHANNEL).sqrt().min(floor_most);
                return floor * cell * (roots - 1.0).max(0.0) * BASIN_FLOOR * size[k];
            }
            let flow = (area_of[k] / FLOOR_FULL).min(FLOOR_LAST);
            floor
                * cell
                * (floor_most - 1.0)
                * flow.powf(FLOOR_GROWTH)
                * if inner[k] { INNER_FLOOR } else { 1.0 }
                * size[k]
                * (1.0 + CRUSHED_FLOOR * crushed[k])
        });
        for k in 0..n {
            let d = down[k];
            if d == usize::MAX || outlet[k] || area_of[k] < BED {
                continue;
            }
            let (px, py) = smooth_pos(k);
            let (qx, qy) = smooth_pos(d);
            let width = floors[k];
            put(Bed {
                x: (px, qx),
                y: (py, qy),
                z: (z[k], z[d]),
                lift: lift(k),
                cut: (cut[k], cut[d]),
                floor: width,
                fan: if low[k] { BASIN_FAN * width } else { 0.0 },
                hill: if inner[k] { INNER_HILL } else { 1.0 },
            });
        }
        // The foot is at the height of the ground: each outlet next to the
        // area, and each node of a low basin, is a bed of no length at zero.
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
            if next || foot[k] > 0.0 {
                let (px, py) = pos[k];
                put(Bed {
                    x: (px, px),
                    y: (py, py),
                    z: (0.0, 0.0),
                    lift: lift(k),
                    cut: (cut[k], cut[k]),
                    // The floor of a basin covers the ground between its
                    // nodes.
                    floor: if foot[k] > 0.0 { 1.3 * cell } else { 0.0 },
                    fan: if foot[k] > 0.0 { 2.0 * cell } else { 0.0 },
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
        let marks: Vec<u64> = par::cells(n, |k| {
            let d = if down[k] == usize::MAX {
                u64::MAX
            } else {
                let q = down[k];
                (((first.1 + (q / nx) as i64) as u64) << 32) ^ ((first.0 + (q % nx) as i64) as u64)
            };
            let z = (z[k] as f32).to_bits() as u64;
            let w = u64::from((half[k] as f32).to_bits()).rotate_left(17);
            d.wrapping_mul(0x9e37_79b9_7f4a_7c15)
                ^ (z << 1)
                ^ w
                ^ u64::from(outlet[k])
                ^ u64::from((drain[k] as f32).to_bits()).rotate_left(29)
                ^ u64::from((cut[k] as f32).to_bits()).rotate_left(53)
                ^ u64::from((floors[k] as f32).to_bits()).rotate_left(41)
                ^ strata.as_ref().map_or(0, |strata| strata.mark(k))
        });
        let mut mountains = Mountains {
            plane,
            origin: (x0, y0),
            first,
            marks,
            downs,
            z,
            areas: area_of,
            floors,
            cell,
            size: (nx, ny),
            foot,
            half,
            peak: Vec::new(),
            peak_first: (0, 0),
            peak_size: (0, 0),
            basin_pull,
            bounds: buckets
                .iter()
                .map(|beds: &Vec<Bed>| Bounds::new(beds))
                .collect(),
            buckets,
            bucket_origin: origin,
            bucket,
            count,
            scale: 1.0,
            hill: HILL_SLOPE * m_per_rad,
            seed,
            elevation: map.elevation(),
            ground,
            strata,
            carved: None,
            middle,
            reach: reach + pad,
            area,
        };

        if stop() {
            return None;
        }
        // The heights have a fixed scale, so that more paint does not
        // change the heights far from it. A range as wide as the Alps has
        // about the height of the setting, and a soft cap keeps a wider
        // range near it.
        let h = mountains.area.height_m;
        mountains.scale = BED_SCALE * h / CALIBRATION_M;
        mountains.hill *= (h / HILL_FULL_M).min(1.0);
        mountains.find_peaks();
        if let Some(water) = mountains.area.water {
            mountains.carved = Some(mountains.carve(map, &pos, &water, device, stop)?);
        }
        Some(mountains)
    }

    /// Finds the highest relief near each place: the relief over the
    /// outlets at a grid of samples, with the largest value within
    /// `FULL_WIDTH`, smoothed. The marks take it, so a change of the peak
    /// relief changes the mountains near it.
    fn find_peaks(&mut self) {
        let (nx, ny) = self.size;
        // The points are on a grid fixed to the anchor, so more paint does
        // not move them.
        let p = PEAK_STEP as i64;
        let (fx, fy) = self.first;
        let first = (fx.div_euclid(p), fy.div_euclid(p));
        let px = ((fx + nx as i64 - 1).div_euclid(p) - first.0 + 1) as usize;
        let py = ((fy + ny as i64 - 1).div_euclid(p) - first.1 + 1) as usize;
        let step = PEAK_STEP as f64 * self.cell;
        let relief = par::tasks(py, |j| {
            let at = |i: usize| {
                let x = (first.0 + i as i64) as f64 * step;
                let y = (first.1 + j as i64) as f64 * step;
                if self.foot_at(x, y) <= 0.0 {
                    return 0.0;
                }
                self.relief_with(x, y, None).max(0.0)
            };
            (0..px).map(at).collect::<Vec<f64>>()
        })
        .concat();
        let s = SIZE_KM / self.area.world_km;
        let reach = (FULL_WIDTH * s / step).round() as usize;
        let peak = box_blur(&max_filter(&relief, px, py, reach), px, py, reach / 2);
        for (k, mark) in self.marks.iter_mut().enumerate() {
            let (gi, gj) = (fx + (k % nx) as i64, fy + (k / nx) as i64);
            let (i, j) = (
                (gi.div_euclid(p) - first.0) as usize,
                (gj.div_euclid(p) - first.1) as usize,
            );
            let bits = u64::from((peak[j * px + i] as f32).to_bits());
            *mark ^= bits.rotate_left(41);
        }
        self.peak = peak;
        self.peak_first = first;
        self.peak_size = (px, py);
    }

    /// The highest relief near a place of the plane, in meters.
    fn peak_at(&self, x: f64, y: f64) -> f64 {
        let (px, py) = self.peak_size;
        let step = PEAK_STEP as f64 * self.cell;
        let (x0, y0) = (self.peak_first.0 as f64, self.peak_first.1 as f64);
        let fx = (x / step - x0).clamp(0.0, (px - 1) as f64);
        let fy = (y / step - y0).clamp(0.0, (py - 1) as f64);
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
        bilinear(v, self.origin, self.cell, self.size, x, y)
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

    /// The relief at a place of the plane over the roughed-out ground: the
    /// lowest of the hillsides that rise from the beds near it. With a
    /// part `scaled`, the relief of the beds scales by it and the large
    /// rivers cut below the ground.
    fn relief_with(&self, x: f64, y: f64, scaled: Option<f64>) -> f64 {
        // The part is equal for all the beds, so the limits of the buckets
        // stay true.
        let steeper = (self.strata.as_ref()).map_or(1.0, |strata| strata.hill_at(x, y));
        let (scale, hill) = (self.scale, self.hill * steeper);
        let wall = GORGE_WALL * SIZE_KM / self.area.world_km;
        let o = self.bucket_origin;
        let bx = ((x - o.0) / self.bucket).floor() as i64;
        let by = ((y - o.1) / self.bucket).floor() as i64;
        let mut best = f64::INFINITY;
        for ring in 1..=4i64 {
            for v in by - ring..=by + ring {
                for u in bx - ring..=bx + ring {
                    if u < 0 || v < 0 || u >= self.count.0 as i64 || v >= self.count.1 as i64 {
                        continue;
                    }
                    if ring > 1 && (u - bx).abs() < ring && (v - by).abs() < ring {
                        continue;
                    }
                    let b = v as usize * self.count.0 + u as usize;
                    if self.bounds[b].least((x, y), scale, hill, wall, scaled) > best {
                        continue;
                    }
                    for bed in &self.buckets[b] {
                        let (dx, dy) = (bed.x.1 - bed.x.0, bed.y.1 - bed.y.0);
                        let len2 = dx * dx + dy * dy;
                        let t = if len2 > 0.0 {
                            (((x - bed.x.0) * dx + (y - bed.y.0) * dy) / len2).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let d = (x - bed.x.0 - t * dx).hypot(y - bed.y.0 - t * dy);
                        let d = (d - bed.floor).max(0.0);
                        let d = if bed.fan > 0.0 {
                            d * d / (d + bed.fan)
                        } else {
                            d
                        };
                        let h = bed.lift
                            + scale * (bed.z.0 + (bed.z.1 - bed.z.0) * t)
                            + hill * bed.hill * d;
                        let h = match scaled {
                            Some(part) => {
                                let cut = bed.cut.0 + (bed.cut.1 - bed.cut.0) * t;
                                part * h - cut * (1.0 - smoothstep(0.0, wall, d))
                            }
                            None => h,
                        };
                        best = best.min(h);
                    }
                }
            }
            if best.is_finite() && ring >= 2 {
                break;
            }
        }
        if best.is_finite() { best } else { 0.0 }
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
        // The relief has a soft cap at the relief setting, below the top of
        // the elevation range. The relief stands on the ground that the user roughed out, so a
        // steep front stays steep and no front shows where there was none.
        let under = self.ground.rough_at(x, y);
        let setting = self.area.height_m;
        let top = relief_of(setting, self.elevation.max, under);
        // Ground at the top of the range has no room for relief.
        if top <= 0.0 {
            return old_m;
        }
        // A narrow area has short rivers and too little relief of its own,
        // so its relief rises to the relief of its massifs, and a wide area
        // with too much relief comes down to them.
        let width = self.width_part(x, y);
        let massif = 0.6 * smooth2(x, y, MASSIF_SIZE * s, self.seed ^ SALT_MASSIF)
            + 0.4 * smooth2(x, y, 0.45 * MASSIF_SIZE * s, self.seed ^ SALT_MASSIF ^ 1);
        let target = setting
            * (MASSIF_LOW + (MASSIF_TOP - MASSIF_LOW) * (0.5 + 0.5 * massif).clamp(0.0, 1.0));
        let gain = target / self.peak_at(x, y).max(1.0);
        let part = gain * self.foothills(x, y, width) * top / setting;
        let h = self.relief_with(x, y, Some(part));
        let detail = DETAIL * top * fractal_with(p, DETAIL_SIZE * s, self.seed ^ SALT_DETAIL, 4, 2);
        let m = under + h + detail * smoothstep(0.0, 0.3 * top, h);
        let cap = (CAP * top).min(most_relief(self.elevation.max, under));
        // The cap leaves the ground below the knee as it is, and it bends
        // the ground above it toward the cap, so only the summits come
        // together.
        let knee = KNEE * cap;
        let m = if m > under + knee {
            under + knee + (cap - knee) * ((m - under - knee) / (cap - knee)).tanh()
        } else {
            m
        };
        let m = m + self.carved.as_ref().map_or(0.0, |carved| carved.at(x, y));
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
        let (e, nn) = (self.plane.east, self.plane.north);
        crate::area::plane_rects(map, r, 12, |a, b| {
            normalize(add(
                self.plane.center,
                add(scale(e, a.tan()), scale(nn, b.tan())),
            ))
        })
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
        // The water of the particles changes the whole range.
        let near = |o: &&Mountains| {
            o.cell == self.cell
                && o.plane.center == self.plane.center
                && o.carved.is_none()
                && self.carved.is_none()
        };
        let Some(old) = old.filter(near) else {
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
        self.mountains_over(mountains, changes, None, &|| false)
            .map_or(0, |(changed, _)| changed)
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
        self.mountain_changes_until(mountains, changes, ground, &|| false)
            .expect("the mountains do not stop")
    }

    /// Lays mountains, as `mountain_changes_over` does, and stops when
    /// `stop` returns true. Mountains that stop give `None`, and they can
    /// leave a part of their texels laid.
    pub fn mountain_changes_until(
        &mut self,
        mountains: &Mountains,
        changes: &MountainChanges,
        ground: &Heightmap,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<[Option<TexelRect>; FACES]> {
        self.mountains_over(mountains, changes, Some(ground), stop)
            .map(|(_, touched)| touched)
    }

    fn mountains_over(
        &mut self,
        mountains: &Mountains,
        changes: &MountainChanges,
        ground: Option<&Heightmap>,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<(usize, [Option<TexelRect>; FACES])> {
        let rects: Vec<_> = (changes.rects.iter())
            .map(|&r| mountains.rects_of(self, r))
            .collect();
        self.lay_over_until(
            &rects,
            ground,
            |start, p| mountains.level_of(start, p),
            stop,
        )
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
        erosion.steps_without_deposits(&brushes, rate, MOUNTAINS_ERODE_STEPS);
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
        area_at(seed, 0.0)
    }

    /// The area of `area` with its middle at longitude `lon`.
    fn area_at(seed: u32, lon: f64) -> MountainArea {
        let ring = (0..24)
            .map(|k| {
                let t = std::f64::consts::TAU * k as f64 / 24.0;
                lonlat_to_dir(lon + 6.0 * t.cos(), 2.5 * t.sin())
            })
            .collect();
        MountainArea {
            anchor: lonlat_to_dir(lon - 6.0, 0.0),
            rings: vec![ring],
            height_m: MOUNTAINS_HEIGHT_M,
            world_km: 6371.0,
            seed,
            limits: Limits::default(),
            plateau: 0.0,
            basins: 0.0,
            valleys: 0.3,
            variance: 0.6,
            divide: 0.5,
            rock: None,
            water: None,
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
        for (plateau, basins) in [(0.0, 0.0), (0.8, 0.0), (0.0, 1.0)] {
            paint_in_parts(plateau, basins);
        }
    }

    fn paint_in_parts(plateau: f64, basins: f64) {
        let start = Elevation::default().level(200.0);
        let mut map = Heightmap::new(512, start);
        map.begin_stroke();
        let mut old: Option<Mountains> = None;
        for to in [-2.0, 1.0, 6.0] {
            let area = MountainArea {
                plateau,
                basins,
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

    /// The levels of mountains on flat ground in a band along the equator
    /// from 0 to `to_lon` degrees of longitude, grown from `old`.
    fn band(to_lon: f64, old: Option<&Mountains>) -> (Mountains, Vec<u16>) {
        // A ring of small steps around two half circles of `radius` degrees.
        let radius = 2.9;
        let half = |lon: f64, from: f64| {
            (0..=24).map(move |k| {
                let t = from + std::f64::consts::PI * f64::from(k) / 24.0;
                (lon + radius * t.cos(), radius * t.sin())
            })
        };
        let side = |from: f64, to: f64, lat: f64| {
            let steps = ((to - from).abs() * 4.0).ceil() as usize;
            (1..steps).map(move |k| (from + (to - from) * k as f64 / steps as f64, lat))
        };
        let ring = (half(to_lon, -std::f64::consts::FRAC_PI_2))
            .chain(side(to_lon, 0.0, radius))
            .chain(half(0.0, std::f64::consts::FRAC_PI_2))
            .chain(side(0.0, to_lon, -radius))
            .map(|(lon, lat)| lonlat_to_dir(lon, lat))
            .collect();
        let area = MountainArea {
            anchor: lonlat_to_dir(0.0, 0.0),
            rings: vec![ring],
            ..area(7)
        };
        let mut map = Heightmap::new(512, Elevation::default().level(200.0));
        let mountains = Mountains::grow(area, &map, old);
        map.begin_stroke();
        map.mountains(&mountains);
        map.end_stroke();
        let n = map.face_size() as i64;
        let levels = (0..FACES)
            .flat_map(|f| (0..n * n).map(move |k| (f, k % n, k / n)))
            .map(|(f, x, y)| map.get(f, x, y))
            .collect();
        (mountains, levels)
    }

    #[test]
    fn more_paint_keeps_the_mountains_far_from_it() {
        let (first, before) = band(20.0, None);
        let (_, after) = band(32.0, Some(&first));
        let map = Heightmap::new(512, 0);
        let n = map.face_size();
        let start = Elevation::default().level(200.0);
        let far = (0..FACES * n * n).filter(|&k| {
            let (lon, lat) =
                crate::math::dir_to_lonlat(map.texel_dir(k / (n * n), k % n, k / n % n));
            lon < 10.0 && lat.abs() < 6.0
        });
        let far: Vec<usize> = far.collect();
        assert!(far.iter().filter(|&&k| before[k] != start).count() > 100);
        let changed = far.iter().filter(|&&k| before[k] != after[k]).count();
        assert_eq!(changed, 0);
    }

    #[test]
    fn equal_areas_give_equal_results() {
        assert_eq!(lay(3), lay(3));
    }

    /// The number of texels in the inner half of the area of `area_at`
    /// that keep the ground from before.
    fn low_inside(basins: f64, lon0: f64) -> usize {
        let start = Elevation::default().level(200.0);
        let mut map = Heightmap::new(512, start);
        let mountains = Mountains::new(
            MountainArea {
                basins,
                ..area_at(2, lon0)
            },
            &map,
        );
        map.begin_stroke();
        map.mountains(&mountains);
        map.end_stroke();
        let n = map.face_size() as i64;
        (0..FACES)
            .flat_map(|f| (0..n * n).map(move |k| (f, k % n, k / n)))
            .filter(|&(f, x, y)| {
                let (lon, lat) =
                    crate::math::dir_to_lonlat(map.texel_dir(f, x as usize, y as usize));
                ((lon - lon0) / 3.0).powi(2) + (lat / 1.25).powi(2) < 1.0
                    && map.get(f, x, y) == start
            })
            .count()
    }

    #[test]
    fn basins_keep_the_ground_from_before_inside_the_area() {
        assert_eq!(low_inside(0.0, 0.0), 0);
        assert!(low_inside(1.0, 0.0) > 0);
    }

    #[test]
    fn an_area_across_a_face_edge_raises_each_texel_inside() {
        assert_eq!(low_inside(0.0, 45.0), 0);
    }

    #[test]
    fn the_mountains_only_raise_the_ground() {
        let start = Elevation::default().level(200.0);
        let levels = lay(5);
        assert!(levels.iter().all(|&l| l >= start));
        assert!(levels.iter().any(|&l| l > start + 100));
    }

    /// The highest ground in meters after mountains of `height_m` on flat
    /// ground at `ground_m`, in a range with the top `top_m`, and the
    /// number of texels at the top of the range.
    fn highest(ground_m: f64, top_m: f64, height_m: f64) -> (f64, usize) {
        let mut map = Heightmap::new(512, Elevation::default().level(ground_m));
        let range = Elevation::new(-6000.0, top_m).unwrap();
        map.set_range(range, crate::RangeMode::Keep).unwrap();
        let mountains = Mountains::new(
            MountainArea {
                height_m,
                ..area(4)
            },
            &map,
        );
        map.begin_stroke();
        map.mountains(&mountains);
        map.end_stroke();
        let n = map.face_size() as i64;
        let levels: Vec<u16> = (0..FACES)
            .flat_map(|f| (0..n * n).map(move |k| (f, k % n, k / n)))
            .map(|(f, x, y)| map.get(f, x, y))
            .collect();
        let most = levels.iter().copied().max().unwrap();
        let at_top = levels.iter().filter(|&&l| l == range.level(top_m)).count();
        (range.meters(most), at_top)
    }

    #[test]
    fn the_relief_setting_is_the_relief_over_the_ground_where_the_rivers_leave() {
        let (most, at_top) = highest(4000.0, 9000.0, 3000.0);
        assert!(most > 5500.0 && most <= 7000.5, "{most}");
        assert_eq!(at_top, 0);
    }

    #[test]
    fn the_peaks_stay_below_the_top_of_the_range() {
        let (most, at_top) = highest(200.0, 3000.0, 7000.0);
        assert!(most < 3000.0, "{most}");
        assert_eq!(at_top, 0);
    }

    #[test]
    fn the_mountains_keep_ground_at_the_top_of_the_range() {
        let mut map = Heightmap::new(512, u16::MAX);
        let mountains = Mountains::new(area(5), &map);
        map.begin_stroke();
        map.mountains(&mountains);
        map.end_stroke();
        let n = map.face_size() as i64;
        let low = (0..FACES)
            .flat_map(|f| (0..n * n).map(move |k| (f, k % n, k / n)))
            .map(|(f, x, y)| map.get(f, x, y))
            .min();
        assert_eq!(low, Some(u16::MAX));
    }
}
