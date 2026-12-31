//! The basin brush.
//!
//! The brush makes a watershed from a painted area and one or more rivers.
//! The area has rings, and a place is in the area if it is inside an odd
//! number of rings, so the area can have several parts and holes. Each
//! river goes from its source at the first point to its end. A river that
//! comes near an earlier river joins it as a tributary. Another river has
//! its own outlet, where the line leaves the area or ends. A network of
//! streams grows from the rivers and the other outlets over the area, and
//! the start surface rises along it. In a part of the area with no drawn
//! river, the outlets are the places where the network leaves the part.
//!
//! The rivers have fixed levels on concave profiles, at or below the old
//! ground. The ground of the area evolves with stream-power erosion,
//! deposition, and hillslope diffusion, on a pyramid of levels from coarse cells to
//! fine cells. The water drains to the rivers, to the coast, and to the low
//! places of the side, and the rest of the side is a wall. The start
//! surface rises by up to the Height setting over low old ground, and the streams
//! cut into it for a fixed time, so the divides and the large forms of the
//! old ground stay. Each finer level takes the change of the coarser level
//! and adds rough ground at its scale, so the gullies of all sizes come from the erosion. Each level adds
//! channels with less water than the coarser level, and the large channels
//! of the coarser level keep their levels. Last, the rivers are cut into
//! the texels as thin channels.
//!
//! With the `particles` setting, particles of water take the place of this
//! erosion. The levels of the pyramid then only add rough ground, and the
//! particles erode the finest one. They start on the streams of the network,
//! and a trench holds them on the drawn rivers.

use std::collections::BinaryHeap;
use std::f64::consts::{FRAC_PI_2, PI, SQRT_2};
use std::sync::Arc;

use crate::basin_evolve::{Area, Evolution, evolve, route_branching};
use crate::basin_network::Ground;
use crate::channel::{ChannelCurve, ChannelCut, ChannelLines, ChannelShape, channel_size};
use crate::erode::Erosion;
use crate::flow::{
    CoarseHeights, Grid, Low, NONE, OUT, Routing, WINDOW_CELLS, Window, WindowHeights, flow_noise,
    level_curves,
};
use crate::heightmap::{Heightmap, Limits, TexelRect, brush_rect, hash, noise3x};
use crate::line::StrokeLine;
use crate::math::{V3, add, angle, cross, dot, normalize, scale};
use crate::par;
use crate::particles::{ParticleSettings, Particles, RunWater, Stream};
use crate::queue::FloodQueue;
use crate::rain::Rain;

/// The smallest and the largest Density setting, in kilometers.
pub const BASIN_DENSITY_KM: (f64, f64) = (2.0, 200.0);

/// The brush radius is this number of cells or more, if the texels of the
/// heightmap are small enough.
const MIN_RADIUS_CELLS: f64 = 8.0;

/// The mean distance between two tributaries is this number of cells or
/// more.
const MIN_DENSITY_CELLS: f64 = 4.0;

/// The mean distance between two tributaries is this number of half-widths
/// of the basin or less.
const MAX_DENSITY: f64 = 4.0;

/// The smallest bumps of the start surface are this many cells in size or
/// more.
const SMALLEST_BUMP: f64 = 4.0;

/// The size of the bumps of the start surface, in tributary distances.
const WAVELENGTH: f64 = 1.6;

/// A tributary drains this area or more, in cells of even rain, for each
/// cell of the radius and each cell of the tributary distance.
const TRIBUTARY_AREA: f64 = 0.8;

/// The noise of the start surface, as a part of the relief.
const NOISE: f64 = 0.05;

/// The first level has this many cells in the half-width or more, and this
/// many cells in the tributary distance or more.
const COARSE_RADIUS_CELLS: f64 = 12.0;
const COARSE_DENSITY_CELLS: f64 = 6.0;

/// The number of steps of the first level, of a finer level with cells of
/// the window or larger, and of a level with smaller cells.
const COARSE_STEPS: usize = 48;
const LEVEL_STEPS: usize = 16;
const FINE_STEPS: usize = 5;

/// The exponent of the drained area in the stream-power law. The exponent
/// of the slope is 1.
pub(crate) const AREA_EXPONENT: f64 = 0.6;

/// The depth of the bed of the largest channel, in meters.
const DEPTH_M: f64 = 10.0;

/// The depth of the bed of the largest channel is at most this part of the
/// Height setting.
const DEPTH_SHARE: f64 = 0.1;

/// Half of the diagonal of a cell, in cells, with a small margin.
const HALF_DIAGONAL: f64 = 0.75;

/// The smallest drop of the main river from a cell to the next cell, in
/// 16-bit steps.
const RIVER_STEP: f64 = 0.01;

/// The half-width of the mouth, as a part of the brush radius.
const MOUTH: f64 = 0.3;

/// The level of the rivers near a cell and the height of the old ground
/// above it are means over about this part of the half-width.
const LOCAL: f64 = 0.5;

/// The change goes to zero over this part of the brush radius at the side
/// of the area.
const EDGE: f64 = 0.1;

/// The height of the rough ground of a finer level, as a part of the relief
/// of the coarser level between a cell and its neighbors.
const ROUGH: f64 = 0.15;

/// The finest level has this number of cells along one side or fewer.
const FINE_CELLS: usize = 1024;

/// On each level, the erosion fronts cut back from the rivers and the
/// outlets over the cells with χ below this part of the cells, so the
/// streams reach the level of their outlets and the divides keep the uplift.
const FRONT: f64 = 0.25;

/// The part `FRONT` on the finer levels, so their small valleys reach
/// farther into the uplands between the large valleys.
const FINE_FRONT: f64 = 0.4;

/// A channel of a level with this many times the water of its smallest
/// channel keeps its level on the finer levels.
const FROZEN: f64 = 4.0;

/// The uplift during a run, as a part of the height of each cell above its
/// outlet over the time of the run.
const GRADE: f64 = 1.0;

/// Each level has channels with this many times less water than the
/// coarser level, down to the smallest channel of the Erosion setting.
const STAGE: f64 = 4.0;

/// The valley of a river is this many half-widths wide at the outlet of
/// the river with the most water, and its ground has this part less height
/// above the river at the river.
const VALLEY: f64 = 0.12;
const VALLEY_DEPTH: f64 = 0.6;

/// The uplift fades out over this part of the half-width at the side of the
/// area and at the coast. The cells of that band at the side keep the start
/// surface, so the side meets the old ground and no stream cuts along it.
const UPLIFT_FADE: f64 = 0.15;

/// The uplift reaches its full height at this part of the half-width from
/// the coast, so the coast has a lowland.
const LOWLAND: f64 = 1.0;

/// At the middle age, the diffusion length of each level is this many of its
/// cells, so creep rounds the crests and the channels at the scale of the
/// level and keeps the larger forms.
const CREEP_CELLS: f64 = 0.5;

/// At the middle Erosion setting, the smallest channel of a finer level
/// drains this many of its cells. The number changes by `GULLY_RANGE` from
/// the middle to an Erosion setting of 0 and of 1.
const GULLY_CELLS: f64 = 3.0;
const GULLY_RANGE: f64 = 4.0;

/// The erodibility of a hillslope cell, as a part of the erodibility of a
/// channel cell, so the valley sides erode less than the channels and the
/// valleys stay narrow.
const HILL: f64 = 0.3;

/// The diffusivity of young land, as a part of `CREEP_CELLS` squared, and
/// the factor by which it grows to old land, so old land has rounder crests
/// and keeps its narrow valleys.
const CREEP_YOUNG: f64 = 0.25;
const CREEP_AGE: f64 = 4.0;

/// Old land has this part less of the relief of young land above its
/// channels.
const WORN: f64 = 0.4;

/// On old land, the floor of the main river is this many kilometers wide at
/// its outlet, and the floor of a smaller river is narrower by the square
/// root of its water (Leopold and Maddock 1953). A floor needs a low,
/// gentle river: it narrows to none where the river is above `FLOOR_LOW`
/// of the range from the lowest river to the highest crest, and where its
/// slope is `FLOOR_GENTLE` times the mean slope of the rivers or more.
/// Land of the middle age has floors of `FLOOR_MIDDLE` of that width, and
/// young land none.
const FLOOR_KM: f64 = 3.0;
const FLOOR_LOW: f64 = 0.3;
const FLOOR_GENTLE: f64 = 1.0;
const FLOOR_MIDDLE: f64 = 0.15;

/// The number of lakes for each tributary distance along the main river at
/// a Lakes setting of 1. The radius of a dam, the least distance of a lake
/// to the main river and to the edge of the area, and the least distance
/// between two lakes, as parts of the tributary distance. The height of a
/// dam, as a part of the height of the relief.
const LAKES: f64 = 0.5;
const LAKE_DAM: f64 = 0.12;
const LAKE_GAP: f64 = 0.3;
const LAKE_SPACING: f64 = 1.0;
const LAKE_DEPTH: f64 = 0.2;

/// A dam needs ground on both sides of its stream that rises by this part of
/// the height of the dam or more.
const LAKE_WALL: f64 = 0.3;

/// A lake stands on a stream with this part of the water of a tributary or
/// more.
const LAKE_WATER: f64 = 0.25;

/// A cut of the ground gets less within this height above sea level, in
/// meters.
const COAST_M: f64 = 10.0;

const SALT_BASIN: u32 = 0x5b2e_93c7;
const SALT_ROCK: u32 = 0x2c9f_41d5;
const SALT_GULLY: u32 = 0x7f4a_7c15;

/// The water of the smallest channels changes from place to place by up to
/// this many times.
const GULLY_VARY: f64 = 4.0;

/// The rough ground of a stage, as `ROUGH` is for a finer level.
const STAGE_ROUGH: f64 = 0.15;

/// The erodibility of hard rock is this many times less than the mean, and
/// of soft rock this many times more.
const ROCK: f64 = 3.0;
const SALT_NETWORK: u32 = 0x3c6e_f372;

/// The size of the bends of the network, in tributary distances.
const BENDS: f64 = 1.5;

/// A river that comes within this many coarse cells of an earlier river
/// joins it.
const JOIN: f64 = 2.0;

/// With particles, an area has this number of cells along one side or fewer,
/// with this room around it.
const AREA_CELLS: usize = 768;
const MARGIN_CELLS: f64 = 8.0;

/// With particles, the largest cells of an area with this many cells in its half-width, in
/// kilometers. A larger area can have larger cells.
const CELL_KM: f64 = 1.6;
const GOOD_RADIUS_CELLS: f64 = 64.0;

/// The particles take a smaller cell as a cell of this size, in kilometers.
/// Thus a small area has as many valleys as a large area.
const MODEL_CELL_KM: f64 = 1.2;

/// The effect of the particles goes to zero over this part of the half-width
/// at the side of the area. At the coast, the full effect stays.
const PARTICLE_FADE: f64 = 0.2;

/// The half-width of the trench that holds the water on a drawn river, in
/// cells, and its depth, in meters for each kilometer of the half-width.
const TRENCH_CELLS: f64 = 4.0;
const TRENCH_SLOPE: f64 = 30.0;

/// The lowest land for the particles, in meters above the sea.
const SHORE_M: f32 = 0.1;

/// The time of the particles at the smallest and the largest Age setting, in
/// million years.
const AGE_MYR: (f64, f64) = (1.0, 9.0);

/// The time of the particles for an Age setting, in million years.
fn basin_time(age: f64) -> f64 {
    AGE_MYR.0 * (AGE_MYR.1 / AGE_MYR.0).powf(age)
}

/// With particles, the noise lowers the old ground by this part of its height
/// above the sea or less.
const NOISE_DEPTH: f64 = 0.5;

/// The settings of a basin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BasinSpec {
    /// The uplift of the basin where the old ground is low above the
    /// rivers, in 16-bit steps. Where the old ground is higher above the
    /// rivers by this height or more, the basin has no uplift and only cuts
    /// the old ground.
    pub height: f64,
    /// The mean distance between two tributaries along the main river, as an
    /// angle, in radians.
    pub density: f64,
    /// The seed of the network.
    pub seed: u32,
    /// The erosion of the hillslopes, from 0 to 1. Less erosion gives
    /// fewer gullies and smooth slopes between them, and more erosion gives
    /// a gully down each slope.
    pub erosion: f64,
    /// The age of the land, from 0 for young land to 1 for old land. Old
    /// land has round slopes and flat valley floors.
    pub age: f64,
    /// The amount of lakes, from 0 for none to 1.
    pub lakes: f64,
    /// How far the drawn rivers cut below the old ground, from 0 to 1. At
    /// 0, each river follows the lowest old ground along it. At 1, it
    /// follows the concave profile of the network.
    pub river_cut: f64,
    /// The deposition, from 0 for none to 1: how much of the sediment from
    /// upstream settles. The sediment fills the low parts of the valleys and
    /// the lowlands where the valleys end.
    pub deposition: f64,
    /// The branching of the valleys, from 0 to 1. More branching gives
    /// streams that join and valleys that branch.
    pub branching: f64,
    /// Whether the basin can raise the ground. If not, it only cuts the old
    /// ground.
    pub uplift: bool,
    /// The particles that erode the ground in place of the stream-power
    /// erosion, or none. With them, the age sets the time of the erosion, and
    /// the erosion, the deposition, the branching, and the rain have no
    /// effect.
    pub particles: Option<ParticleSettings>,
    pub rain: Rain,
    pub channel: ChannelShape,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    pub limits: Limits,
}

/// The area and the rivers of one basin.
#[derive(Clone, Debug)]
pub struct BasinLine {
    spec: BasinSpec,
    /// The rings of the area. Each ring is closed from its last point to its
    /// first. A place is in the area if it is inside an odd number of rings.
    rings: Vec<Vec<V3>>,
    /// The half-width of the basin, in radians.
    width: f64,
    face_size: usize,
    /// The rivers, in the order that they were drawn.
    rivers: Vec<StrokeLine>,
}

impl BasinLine {
    /// Starts a basin with no rivers in an area of rings, on a heightmap
    /// with `face_size` texels along one side of a face. A ring of less than
    /// three points is not used. The settings go inside their limits.
    pub fn new(spec: BasinSpec, rings: &[Vec<V3>], face_size: usize) -> BasinLine {
        let rings: Vec<Vec<V3>> = rings
            .iter()
            .filter(|ring| ring.len() >= 3)
            .map(|ring| ring.iter().map(|&p| normalize(p)).collect())
            .collect();
        let width = area_width(&rings);
        BasinLine {
            spec: clamp_spec(spec),
            rings,
            width,
            face_size,
            rivers: Vec::new(),
        }
    }

    /// The same area and rivers with other settings. The settings go
    /// inside their limits.
    pub fn with_spec(&self, spec: BasinSpec) -> BasinLine {
        BasinLine {
            spec: clamp_spec(spec),
            ..self.clone()
        }
    }

    /// True if the area has a ring and a half-width of four texels or more.
    pub fn has_area(&self) -> bool {
        let texel = FRAC_PI_2 / self.face_size as f64;
        !self.rings.is_empty() && self.width >= 4.0 * texel
    }

    /// Starts a new river with no points.
    pub fn begin_river(&mut self) {
        let line = StrokeLine::new(self.width.max(1e-9), self.face_size);
        self.rivers.push(line);
    }

    /// Adds a point to the last river, and starts a river if there is none.
    /// A point near the last point is not added.
    pub fn push(&mut self, dir: V3) {
        if self.rivers.is_empty() {
            self.begin_river();
        }
        if let Some(river) = self.rivers.last_mut() {
            river.push(dir, 1.0);
        }
    }

    /// Removes the last river.
    pub fn pop_river(&mut self) {
        self.rivers.pop();
    }

    /// The number of rivers.
    pub fn rivers(&self) -> usize {
        self.rivers.len()
    }

    /// The direction of each point of river `k`.
    pub fn river(&self, k: usize) -> Vec<V3> {
        self.rivers
            .get(k)
            .map_or(Vec::new(), |r| r.points().collect())
    }

    /// True if a river has two points or more.
    pub fn has_river(&self) -> bool {
        self.rivers.iter().any(|r| r.len() >= 2)
    }

    /// The number of points of the last river.
    pub fn len(&self) -> usize {
        self.rivers.last().map_or(0, StrokeLine::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The length of the last river, in radians.
    pub fn length(&self) -> f64 {
        self.rivers.last().map_or(0.0, StrokeLine::length)
    }

    /// The settings, inside their limits.
    pub fn spec(&self) -> BasinSpec {
        self.spec
    }

    /// The direction of each point of the last river.
    pub fn points(&self) -> Vec<V3> {
        self.rivers
            .len()
            .checked_sub(1)
            .map_or(Vec::new(), |k| self.river(k))
    }

    /// The direction of each point of each ring of the area.
    pub fn rings(&self) -> &[Vec<V3>] {
        &self.rings
    }
}

/// The settings inside their limits.
fn clamp_spec(spec: BasinSpec) -> BasinSpec {
    let spec = if spec.particles.is_some() {
        BasinSpec {
            erosion: 0.5,
            deposition: 0.0,
            branching: 0.0,
            rain: Rain::default(),
            ..spec
        }
    } else {
        spec
    };
    BasinSpec {
        height: spec.height.clamp(0.0, 65535.0),
        erosion: spec.erosion.clamp(0.0, 1.0),
        age: spec.age.clamp(0.0, 1.0),
        lakes: spec.lakes.clamp(0.0, 1.0),
        river_cut: spec.river_cut.clamp(0.0, 1.0),
        deposition: spec.deposition.clamp(0.0, 1.0),
        branching: if spec.branching.is_nan() {
            0.0
        } else {
            spec.branching.clamp(0.0, 1.0)
        },
        ..spec
    }
}

/// The mean direction of the points of the rings.
fn rings_center(rings: &[Vec<V3>]) -> V3 {
    normalize(rings.iter().flatten().fold([0.0; 3], |sum, &p| add(sum, p)))
}

/// The half-width of an area: its area over the length of its rings, in
/// radians. The area of a ring counts as a hole if its first point is inside
/// an odd number of the other rings.
fn area_width(rings: &[Vec<V3>]) -> f64 {
    if rings.is_empty() {
        return 0.0;
    }
    let center = rings_center(rings);
    // The area on the plane that touches the sphere at the center. The lines
    // of the rings are straight on that plane.
    let east = normalize(cross(
        if center[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        },
        center,
    ));
    let north = cross(center, east);
    let flat = |p: V3| {
        let depth = dot(p, center).max(1e-6);
        (dot(p, east) / depth, dot(p, north) / depth)
    };
    let flats: Vec<Vec<(f64, f64)>> = rings
        .iter()
        .map(|ring| ring.iter().map(|&p| flat(p)).collect())
        .collect();
    let contains = |ring: &[(f64, f64)], (u, v): (f64, f64)| {
        let mut inside = false;
        for k in 0..ring.len() {
            let ((ax, ay), (bx, by)) = (ring[k], ring[(k + 1) % ring.len()]);
            if (ay <= v) != (by <= v) && ax + (v - ay) / (by - ay) * (bx - ax) > u {
                inside = !inside;
            }
        }
        inside
    };
    let (mut area, mut length) = (0.0, 0.0);
    for (r, ring) in rings.iter().enumerate() {
        let count = ring.len();
        let mut part = 0.0;
        for k in 0..count {
            let ((ax, ay), (bx, by)) = (flats[r][k], flats[r][(k + 1) % count]);
            part += 0.5 * (ax * by - bx * ay);
            length += angle(ring[k], ring[(k + 1) % count]);
        }
        let around = (flats.iter().enumerate())
            .filter(|&(o, other)| o != r && contains(other, flats[r][0]))
            .count();
        let sign = if around % 2 == 0 { 1.0 } else { -1.0 };
        area += sign * part.abs();
    }
    if length > 0.0 {
        area.abs() / length
    } else {
        0.0
    }
}

/// The new texels of a basin: a face, a rectangle, and its texels row by
/// row. A texel outside the area keeps its level.
#[derive(Clone, Default)]
pub struct BasinCut {
    pub rects: Vec<(usize, TexelRect, Vec<u16>)>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) net: Option<BasinNet>,
}

/// The cells of a basin after the erosion.
#[derive(Clone)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct BasinNet {
    pub(crate) window: Window,
    /// The cells of the area.
    pub(crate) inside: Vec<bool>,
    /// The level of each cell of the area.
    pub(crate) levels: Vec<f64>,
    pub(crate) receiver: Vec<u32>,
    /// The cells of each river, from its source to its end.
    pub(crate) chains: Vec<Vec<usize>>,
    /// The cell that the last cell of each river drains to: `OUT`, or a cell
    /// of an earlier river.
    pub(crate) ends: Vec<u32>,
    /// The other cells where the water leaves the area: at the coast, and
    /// at low places of the side.
    pub(crate) outlets: Vec<usize>,
    /// The rivers inside the area. A tributary ends on the river that it
    /// joins.
    pub(crate) rivers: Vec<StrokeLine>,
}

/// A river of a basin inside the area.
struct River {
    line: StrokeLine,
    /// The earlier river that a tributary joins, and the distance along that
    /// river of the join, in radians. A tributary ends at the join.
    join: Option<(usize, f64)>,
}

/// Makes the basin of an area and its rivers on the ground of `map`. A
/// drawn river that is not in the area is not used.
pub fn basin(map: &Heightmap, line: &BasinLine) -> BasinCut {
    basin_until(map, line, None, &|| false).expect("the basin does not stop")
}

/// Makes the basin, as `basin` does, and stops when `stop` returns true.
/// `stop` is called between the steps of the work. A basin that stops is
/// `None`. `device` runs the water of the particles. `None`: the CPU. The
/// ground is equal with both.
pub fn basin_until(
    map: &Heightmap,
    line: &BasinLine,
    device: Option<Arc<dyn RunWater>>,
    stop: &(dyn Fn() -> bool + Sync),
) -> Option<BasinCut> {
    if !line.has_area() {
        return Some(BasinCut::default());
    }
    let spec = line.spec;
    let n = map.face_size();
    // The half-width of the basin.
    let radius = line.width;
    let window = if spec.particles.is_some() {
        particle_window(&line.rings, radius, n, spec.world_km)
    } else {
        basin_window(&line.rings, radius, n)
    };
    let side = window.cells;
    let count = side * side;
    let cell = FRAC_PI_2 * window.cell as f64 / n as f64;
    let bounds = AreaGrid::new(&line.rings, &window);
    // The sea is outside the basin.
    let elevation = map.elevation();
    let sea = f64::from(elevation.sea_level());
    let land = |p: V3| f64::from(map.sample(p)) >= sea;
    let (old, to_edge) = par::both(|| WindowHeights::new(map, window), || bounds.distances());
    let mut mask: Vec<bool> = (0..count)
        .map(|i| to_edge[i] >= HALF_DIAGONAL && f64::from(old.levels[i]) >= sea)
        .collect();
    let rivers = prepare_rivers(&line.rivers, &bounds, &window, land, JOIN * cell);
    let (chains, _) = river_chains(&rivers, &window, &vec![true; rivers.len()]);
    if !mask.contains(&true) && !chains.iter().any(|chain| chain.len() >= 2) {
        return Some(BasinCut::default());
    };
    for &c in chains.iter().flatten() {
        mask[c] = true;
    }
    if stop() {
        return None;
    }

    let density = spec.density.clamp(
        MIN_DENSITY_CELLS * cell,
        (MAX_DENSITY * radius).max(MIN_DENSITY_CELLS * cell),
    );
    let mean_solid = (0..count).map(|i| window.solid_angle(i)).sum::<f64>() / count as f64;
    let seed = spec.seed ^ SALT_BASIN;
    let basin = Basin {
        map,
        spec,
        rings: &line.rings,
        rivers: &rivers,
        used: chains.iter().map(|c| !c.is_empty()).collect(),
        sea,
        radius,
        density,
        seed,
        min_area: TRIBUTARY_AREA * (density / cell) * (radius / cell) * mean_solid,
        depth: (DEPTH_M / elevation.meters_per_level()).min(DEPTH_SHARE * spec.height),
    };

    // The first level has cells of 2^k cells of the window, with enough
    // cells in the half-width and in the tributary distance. Each finer
    // level halves the cells, to the window and past it.
    let mut factor: usize = 1;
    while radius / (2.0 * factor as f64 * cell) >= COARSE_RADIUS_CELLS
        && density / (2.0 * factor as f64 * cell) >= COARSE_DENSITY_CELLS
    {
        factor *= 2;
    }
    let (mut grid, streams) = basin.first_level(coarser(&window, factor), stop)?;
    let rough_at = |p: V3, size: f64| fractal(p, size, seed) * basin.gap(p);
    if spec.particles.is_some() {
        while grid.window.cell > window.cell {
            let target = coarser(&window, grid.window.cell / 2 / window.cell);
            grid = grid.finer(&basin, target, ROUGH, rough_at);
            if stop() {
                return None;
            }
        }
        grid.erode(&basin, device, stop)?;
    } else {
        grid.evolve(&basin, COARSE_STEPS, 1.0, FRONT, stop)?;

        while grid.window.cell > window.cell
            || (grid.window.cell > 1 && 2 * grid.window.cells <= FINE_CELLS)
        {
            let target = if grid.window.cell > window.cell {
                coarser(&window, grid.window.cell / 2 / window.cell)
            } else {
                Window {
                    cell: grid.window.cell / 2,
                    cells: 2 * grid.window.cells,
                    ..grid.window
                }
            };
            grid = grid.finer(&basin, target, ROUGH, rough_at);
            if stop() {
                return None;
            }
            let steps = if target.cell >= window.cell {
                LEVEL_STEPS
            } else {
                FINE_STEPS
            };
            grid.evolve(&basin, steps, 1.0, FINE_FRONT, stop)?;
        }

        // Then stages on the finest cells add smaller channels, down to the
        // smallest channel of the Erosion setting.
        while grid.has_stage(&basin) {
            if stop() {
                return None;
            }
            grid = grid.stage(&basin);
            grid.evolve(&basin, FINE_STEPS, 1.0, FINE_FRONT, stop)?;
        }
    }

    let fine_cell = FRAC_PI_2 * grid.window.cell as f64 / n as f64;
    let min_water = grid.channel_water(&basin);
    if spec.particles.is_none() {
        // Old land is worn: the relief of each cell above the channel that it
        // drains to is lower by up to `WORN`.
        let worn = WORN * smoothstep(spec.age);
        if worn > 0.0 {
            let routing = grid.route(&basin);
            let mut end = grid.levels.clone();
            for &i in &routing.order {
                let i = i as usize;
                if !routing.channel[i]
                    && let Some(r) = routing.primary(i)
                    && r != OUT
                {
                    end[i] = end[r as usize];
                }
            }
            for i in
                (0..grid.levels.len()).filter(|&i| routing.is_routed(i) && !routing.is_river(i))
            {
                let above = grid.levels[i] - end[i];
                if above > 0.0 {
                    grid.levels[i] = end[i] + above * (1.0 - worn);
                }
            }
        }
        // Old land has flat floors along its large streams.
        let age = if spec.age < 0.5 {
            FLOOR_MIDDLE * smoothstep(spec.age / 0.5)
        } else {
            FLOOR_MIDDLE + (1.0 - FLOOR_MIDDLE) * smoothstep((spec.age - 0.5) / 0.5)
        };
        if age > 0.0 {
            let routing = grid.route(&basin);
            let width = age * FLOOR_KM / (fine_cell * spec.world_km);
            grid.floors(&routing, width, min_water);
        }
    }
    // Each cell of the area gets a path down to a river, and lakes stand behind
    // dams on the streams.
    grid.drain(spec.uplift);
    if spec.lakes > 0.0 {
        let routing = grid.route(&basin);
        let length = streams + rivers.iter().map(|r| r.line.length()).sum::<f64>();
        let count = (spec.lakes * LAKES * length / density).round() as usize;
        grid.lakes(&routing, count, density, LAKE_WATER * min_water, seed);
    }
    if stop() {
        return None;
    }

    // The channels of the rivers and the tributaries of the network, on the
    // finest level. Each cell has one receiver inside the area, so no
    // channel leaves across the side.
    let routing = grid.route(&basin);
    let unit = grid.unit();
    let fine_count = grid.levels.len();
    let receiver: Vec<u32> = par::cells(fine_count, |i| routing.primary(i).unwrap_or(NONE));
    let area: Vec<f32> = par::cells(fine_count, |i| (routing.water[i] * unit) as f32);
    let mut curve_area = area.clone();
    for &c in grid.chains.iter().flatten() {
        curve_area[c] = 0.0;
    }
    let mut curves = level_curves(
        &grid.window,
        &receiver,
        &curve_area,
        basin.min_area,
        &grid.levels,
    );
    // Each river follows its drawn line, not the cells. Its level and its
    // water come from the cells of the river at the same place along the
    // line.
    for (k, river) in rivers.iter().enumerate() {
        if grid.chains[k].is_empty() {
            continue;
        }
        let profile = grid.profile(k);
        let water: Vec<(f64, f64)> = profile
            .iter()
            .zip(&grid.chains[k])
            .map(|(&(u, _), &c)| (u, f64::from(area[c]).max(2.0 * basin.min_area)))
            .collect();
        let points: Vec<V3> = river.line.points().collect();
        let mut drawn = vec![(points[0], 0.0)];
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let steps = (angle(a, b) / fine_cell).ceil().max(1.0) as usize;
            let start = drawn.last().map_or(0.0, |d| d.1);
            for k in 1..=steps {
                let t = k as f64 / steps as f64;
                let p = normalize(add(a, scale(add(b, scale(a, -1.0)), t)));
                drawn.push((p, start + angle(a, b) * t));
            }
        }
        for pair in drawn.windows(2) {
            let ((a, ua), (b, ub)) = (pair[0], pair[1]);
            let um = 0.5 * (ua + ub);
            let at = |u: f64| [profile_at(&profile, u), profile_at(&water, u)];
            let [[la, wa], [lm, wm], [lb, wb]] = [at(ua), at(um), at(ub)];
            curves.push(ChannelCurve {
                points: [a, normalize(add(a, b)), b],
                levels: [la, lm, lb],
                areas: [wa, wm, wb],
                plains: [0.0; 3],
                chance: 0.0,
            });
        }
    }
    let lines = ChannelLines::window(curves, grid.window, spec.world_km);
    let depth = basin.depth;
    let cut = ChannelCut {
        shape: spec.channel,
        depth,
        texel: FRAC_PI_2 / n as f64,
    };

    // The texels take the change of the finest level, and rough ground below
    // its cell size.
    let fine_side = grid.window.cells;
    let change: Vec<f64> = par::cells(fine_count, |i| {
        if grid.inside[i] {
            grid.levels[i] - grid.old[i]
        } else {
            0.0
        }
    });
    let texel_size = FRAC_PI_2 / n as f64;
    // The relief of the finest level between each cell and its neighbors.
    let fine_relief: Vec<f64> = par::cells(fine_count, |i| {
        let near = grid.window.neighbors(i).into_iter().filter(|&j| j != NONE);
        let (low, high) = near.fold((grid.levels[i], grid.levels[i]), |(lo, hi), j| {
            (
                lo.min(grid.levels[j as usize]),
                hi.max(grid.levels[j as usize]),
            )
        });
        high - low
    });
    let edge_width = EDGE * radius;
    // A cut of the ground gets less near sea level, so it does not reach
    // the sea.
    let band = COAST_M / elevation.meters_per_level();
    let ease = |old: f64, new: f64| {
        let above = new - sea;
        if new >= old || above >= band {
            new
        } else {
            old.min(sea + band * ((above - band) / band).exp())
        }
    };
    let texel = |p: V3, old: f64| -> Option<f64> {
        if old < sea {
            return None;
        }
        let (u, v) = grid.window.place(p)?;
        let inside_window = |c: f64| c >= 0.0 && c < fine_side as f64;
        if !inside_window(u) || !inside_window(v) {
            return None;
        }
        // Near the edge of the area, the distance is exact.
        let mut e = bilinear(&grid.edge, fine_side, u, v);
        let mut to_side = bilinear(&grid.side_edge, fine_side, u, v);
        if e.abs() < 2.0 * cell {
            let (uc, vc) = window.place(p)?;
            if let Some(near) = bounds.near(uc, vc) {
                e = near.copysign(e).min(window_border(side, uc, vc)) * cell;
                to_side = to_side.min(near * cell);
            }
        }
        if e <= 0.0 {
            return None;
        }
        let d = bilinear(&grid.distance, fine_side, u, v);
        let mut new = old + bilinear(&change, fine_side, u, v);
        if fine_cell > 1.5 * texel_size {
            // The detail fades out at the main river.
            let calm = smoothstep(d / (3.0 * fine_cell));
            let relief = bilinear(&fine_relief, fine_side, u, v);
            new += 0.5 * ROUGH * relief * fractal(p, fine_cell, seed) * basin.gap(p) * calm;
        }
        if let Some(bin) = lines.window_bin(u, v) {
            let surface = new;
            for curve in lines.near(bin) {
                let at = cut.place(curve, p);
                let weight = cut.channel_weight(&at);
                if weight > 0.0 {
                    let bed = at.level - depth * at.size;
                    new = new.min(surface + weight * (bed - surface));
                }
            }
        }
        if !spec.uplift {
            new = new.min(old);
        }
        // The change goes to zero at the edge of the area. The particles fall all
        // the way to the sea, so their change stays at the coast.
        let fade = if spec.particles.is_some() { to_side } else { e };
        Some(ease(old, old + (new - old) * smoothstep(fade / edge_width)))
    };

    // The cells that hold the water of a lake.
    let pond: Vec<bool> = par::cells(fine_count, |i| {
        routing.is_routed(i) && routing.filled[i] > grid.levels[i] + RIVER_STEP
    });
    let in_pond = |p: V3| {
        grid.window.place(p).is_some_and(|(u, v)| {
            let at = |c: f64| (c.floor().max(0.0) as usize).min(fine_side - 1);
            pond[at(v) * fine_side + at(u)]
        })
    };
    // The texels of the rivers, where the fill of the pits starts too.
    let on_river = |p: V3| {
        grid.window
            .place(p)
            .is_some_and(|(u, v)| bilinear(&grid.distance, fine_side, u, v) < 1.5 * fine_cell)
    };
    let mut rects = Vec::new();
    for (face, rect) in basin_rects(&window, &mask, n) {
        if stop() {
            return None;
        }
        let mut data = Vec::with_capacity((rect.x1 - rect.x0) * (rect.y1 - rect.y0));
        map.read_rect(face, rect, &mut data);
        let before = data.clone();
        let width = rect.x1 - rect.x0;
        let lay = |y: usize, row: &mut [u16]| {
            if stop() {
                return;
            }
            for (x, level) in row.iter_mut().enumerate() {
                let old = f64::from(*level);
                if let Some(new) = texel(map.texel_dir(face, rect.x0 + x, rect.y0 + y), old) {
                    let new = spec.limits.apply(old, new);
                    *level = new.round().clamp(0.0, 65535.0) as u16;
                }
            }
        };
        par::rows(&mut data, width, lay);
        if stop() {
            return None;
        }
        // The blend of the cells can leave small pits in narrow valleys. They
        // fill to their rims, but the lakes stay. The blend and the rough
        // ground can also leave knobs of one texel, which go down to their
        // highest neighbors.
        let raise = |k: usize| {
            let (x, y) = (rect.x0 + k % width, rect.y0 + k / width);
            !in_pond(map.texel_dir(face, x, y))
        };
        let sink = |k: usize| {
            let (x, y) = (rect.x0 + k % width, rect.y0 + k / width);
            on_river(map.texel_dir(face, x, y))
        };
        fill_texels(&mut data, &before, width, &raise, &sink, spec.uplift);
        cap_texels(
            &mut data,
            &before,
            width,
            &raise,
            elevation.sea_level().min(65535) as u16,
        );
        rects.push((face, rect, data));
    }
    Some(BasinCut {
        rects,
        net: Some(BasinNet {
            window: grid.window,
            inside: grid.inside,
            levels: grid.levels,
            receiver,
            chains: grid.chains,
            ends: grid.ends,
            outlets: grid.outlets,
            rivers: rivers.into_iter().map(|r| r.line).collect(),
        }),
    })
}

/// The settings of a basin that each level uses.
struct Basin<'a> {
    map: &'a Heightmap,
    spec: BasinSpec,
    rings: &'a [Vec<V3>],
    rivers: &'a [River],
    /// The rivers with cells in the window.
    used: Vec<bool>,
    sea: f64,
    /// The half-width of the basin and the tributary distance, in radians.
    radius: f64,
    density: f64,
    seed: u32,
    /// The smallest water of a tributary, in steradians of even rain.
    min_area: f64,
    /// The depth of the bed of the largest channel, in 16-bit steps.
    depth: f64,
}

impl Basin<'_> {
    /// From 1 in the basin to 0 past the end of a river with its own
    /// outlet, in a gap along the river: the mouth of the basin.
    fn gap(&self, p: V3) -> f64 {
        let mouth = MOUTH * self.radius;
        let floor = 2.0 * FRAC_PI_2 / self.map.face_size() as f64;
        (self.rivers.iter().filter(|r| r.join.is_none()))
            .map(|river| {
                let (past, side) = river.line.past_end(p);
                1.0 - (1.0 - smoothstep(side / mouth))
                    * smoothstep(past / (0.25 * mouth).max(floor))
            })
            .product::<f64>()
    }

    /// The first level of the basin on `window`: the old ground with noise,
    /// the rivers on their concave profiles, and the uplift. The second value
    /// is the length of the main streams of the network that reach no drawn
    /// river, in radians.
    fn first_level(
        &self,
        window: Window,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<(Level, f64)> {
        let spec = self.spec;
        let side = window.cells;
        let count = side * side;
        let cell = FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
        let dirs: Vec<V3> = par::cells(count, |i| window.cell_dir(i % side, i / side));
        let heights = WindowHeights::new(self.map, window);
        let old: Vec<f64> = heights.levels.iter().map(|&l| f64::from(l)).collect();
        let (chains, ends) = river_chains(self.rivers, &window, &self.used);
        let (edge, side_edge) = area_edge(self.rings, &window, &old, self.sea);
        let rain = if spec.rain.is_even() {
            vec![1.0; count]
        } else {
            let mut erosion = Erosion::window_alone(&heights);
            erosion.set_rain(spec.rain);
            erosion.cell_rain().iter().map(|&r| f64::from(r)).collect()
        };
        let area = AreaSide::new(&window, &edge, &chains, &old, self.sea);
        let unit = window.solid_angle(side / 2 * side + side / 2);
        let water = par::cells(count, |i| window.solid_angle(i) / unit * rain[i]);
        let ground = Ground {
            window: &window,
            inside: &area.inside,
            old: &old,
            water: &water,
            height: spec.height.max(1.0),
            size: (BENDS * self.density).min(self.radius),
            seed: self.seed ^ SALT_NETWORK,
        };
        let outlets = self.first_outlets(&ground, &area, &chains, &side_edge);
        // The network of the streams grows from the rivers and the outlets.
        let seeds: Vec<usize> = chains.iter().flatten().chain(&outlets).copied().collect();
        let distance = river_distances(&window, &seeds, &area.inside, cell);
        let network = ground.grow(&seeds, &distance);
        let to_coast = river_distances(&window, &area.coast, &area.inside, cell);
        let inside = area.reached(&window, &chains, &outlets);
        if stop() {
            return None;
        }
        let places = river_places(self.rivers, &chains, &window, &inside, stop)?;
        let mut level = Level {
            window,
            inside,
            chains,
            ends,
            outlets,
            near: places.iter().map(|p| p.1).collect(),
            distance: places.iter().map(|p| p.0).collect(),
            along: places.iter().map(|p| p.2).collect(),
            edge,
            side_edge,
            rain,
            levels: old.clone(),
            old,
            relief: Vec::new(),
            gully: self.min_area,
            lifts: Vec::new(),
            frozen: Vec::new(),
            bed: vec![0.0; count],
            sea: self.sea,
            seed: self.seed,
            branching: spec.branching,
            noise: flow_noises(&window, spec.branching, self.seed),
            first: None,
        };
        let span = ((LOCAL * self.radius / cell).round() as usize).max(1);

        // The floor of each river at each cell: the lowest old ground at the
        // cell, at the cells next to it, and upstream of it, and not below
        // the sea.
        let floors: Vec<Vec<f64>> = (level.chains.iter())
            .map(|chain| {
                let mut low = f64::MAX;
                chain
                    .iter()
                    .map(|&c| {
                        let near = window.neighbors(c);
                        let around = near.iter().filter(|&&j| j != NONE);
                        let lowest =
                            around.fold(level.old[c], |m, &j| m.min(level.old[j as usize]));
                        low = low.min(lowest);
                        low.max(self.sea)
                    })
                    .collect()
            })
            .collect();
        // The relief of the old ground above the main streams near each cell.
        let lowest = |i: usize| {
            let near = window.neighbors(i);
            let around = near.iter().filter(|&&j| j != NONE);
            (around.fold(level.old[i], |m, &j| m.min(level.old[j as usize]))).max(self.sea)
        };
        let seed_floors: Vec<(usize, f64)> = (level.chains.iter().flatten().copied())
            .zip(floors.iter().flatten().copied())
            .chain(level.outlets.iter().map(|&o| (o, lowest(o))))
            .collect();
        let (floor, streams) = network.floors(lowest, &seed_floors, &level.outlets);
        let floor_level = blur(&floor, &level.inside, side, span);
        let smooth_old = blur(&level.old, &around(&level.inside, side, 8), side, 1);
        let old_rise: Vec<f64> = (0..count)
            .map(|i| (smooth_old[i] - floor_level[i]).max(0.0))
            .collect();
        let local_relief = blur(&old_rise, &level.inside, side, span);
        level.relief = local_relief.iter().map(|&r| r.max(spec.height)).collect();

        // The start surface is the old ground with noise, down to bumps of a
        // few cells. The uplift raises it by the Height setting where the old
        // ground is low above the rivers, and not where it is higher by the
        // Height setting or more. The uplift fades out at the side of the
        // area, at the coast, and in the mouth. With no uplift, the noise only
        // goes down.
        // The uplift is the height of the network of the streams, so the
        // mouths, the coast, and the large streams stay low, and the divides
        // stand highest.
        let network = network.heights();
        let wavelength = WAVELENGTH * self.density;
        let octaves = ((wavelength / (SMALLEST_BUMP * cell)).log2().floor() as u32 + 1).max(3);
        let height = spec.height.max(1.0);
        let start = &level;
        let rise = par::cells(count, |i| {
            if !start.inside[i] {
                return 0.0;
            }
            let octave = |k: u32| {
                let size = f64::from(1u32 << k);
                noise3x(scale(dirs[i], size / wavelength), self.seed.wrapping_add(k)) / size
            };
            let noise = NOISE * start.relief[i] * (0..octaves).map(octave).sum::<f64>();
            // The particles take land at sea level as the sea, so the noise makes
            // no hollow there.
            let deepest = if spec.particles.is_some() {
                NOISE_DEPTH * (start.old[i] - self.sea).max(0.0)
            } else {
                f64::MAX
            };
            if spec.uplift {
                let fade = smoothstep(start.edge[i] / (UPLIFT_FADE * self.radius));
                let low = 1.0 - smoothstep(local_relief[i] / height);
                let lowland = smoothstep(to_coast[i] / (LOWLAND * self.radius));
                spec.height * low * fade * lowland * network[i] * self.gap(dirs[i])
                    + noise.max(-deepest)
            } else {
                -noise.abs().min(deepest)
            }
        });
        for i in (0..count).filter(|&i| level.inside[i]) {
            level.levels[i] += rise[i];
        }
        for (chain, floor) in level.chains.iter().zip(&floors) {
            for (&c, &f) in chain.iter().zip(floor) {
                level.levels[c] = f;
            }
        }
        for &o in &level.outlets {
            level.levels[o] = level.old[o];
        }
        if stop() {
            return None;
        }

        // Each river follows a concave profile from the floor at its end to
        // the floor at its source, linear in χ = ∫ (A0/A)^m dx along the
        // river (Perron and Royden 2013), with the water A of the start
        // surface. `river_cut` blends it with the floor. Its level is the
        // depth of the channel above its bed.
        let routing = level.route(self);
        let unit = level.unit();
        let lift = |c: usize| self.depth * channel_size(routing.water[c] * unit);
        let mut chi = vec![0.0; count];
        let mut river_levels = vec![0.0; count];
        for ((chain, &end), floor) in level.chains.iter().zip(&level.ends).zip(&floors) {
            let Some(&last_cell) = chain.last() else {
                continue;
            };
            let mut below = (end != OUT).then_some(end as usize);
            for &c in chain.iter().rev() {
                chi[c] = below.map_or(0.0, |b| {
                    let run = angle(dirs[b], dirs[c]) / cell;
                    chi[b] + run / routing.water[c].max(1e-9).powf(AREA_EXPONENT)
                });
                below = Some(c);
            }
            let first = floor[0];
            let cut = spec.river_cut;
            let (last, bottom) = match end {
                OUT => (floor[floor.len() - 1], chi[last_cell]),
                e => (river_levels[e as usize], chi[e as usize]),
            };
            let source = (chi[chain[0]] - bottom).max(f64::MIN_POSITIVE);
            for (&c, &f) in chain.iter().zip(floor) {
                let concave = last + (first - last) * (chi[c] - bottom) / source;
                river_levels[c] = f + cut * (f.min(concave) - f) + lift(c);
            }
            downhill_one(&mut river_levels, chain, end);
        }
        for &c in level.chains.iter().flatten() {
            level.levels[c] = river_levels[c];
        }
        level.lifts = (0..level.chains.len())
            .map(|k| level.profile_of(k, &|_, c| lift(c)))
            .collect();

        // Each river lies in a valley that widens with the square root of
        // its water (Leopold and Maddock 1953): near the river, the height
        // of the ground above it is less, by up to `VALLEY_DEPTH` at the
        // river.
        if !level.chains.is_empty() {
            let profiles: Vec<Vec<(f64, f64)>> =
                (0..level.chains.len()).map(|k| level.profile(k)).collect();
            let waters: Vec<Vec<(f64, f64)>> = (0..level.chains.len())
                .map(|k| level.profile_of(k, &|_, c| routing.water[c]))
                .collect();
            let most = (level.chains.iter().flatten())
                .map(|&c| routing.water[c])
                .fold(1e-9, f64::max);
            let start = &level;
            level.levels = par::cells(count, |i| {
                let own = start.levels[i];
                if !start.inside[i] || !routing.is_routed(i) {
                    return own;
                }
                let k = start.near[i];
                if profiles[k].is_empty() || routing.is_river(i) {
                    return own;
                }
                let water = profile_at(&waters[k], start.along[i]);
                let width = VALLEY * self.radius * (water / most).sqrt();
                if start.distance[i] >= width {
                    return own;
                }
                let river = profile_at(&profiles[k], start.along[i]);
                let above = own - river;
                if above > 0.0 {
                    let w = 1.0 - smoothstep(start.distance[i] / width);
                    river + above * (1.0 - VALLEY_DEPTH * w)
                } else {
                    own
                }
            });
        }

        Some((level, streams * cell))
    }

    /// The outlets of the first level. In a part of the area with a river,
    /// an outlet is a low place of the side where the old ground falls out of
    /// the area. In another part, the outlets are the exits of the network.
    fn first_outlets(
        &self,
        ground: &Ground,
        area: &AreaSide,
        chains: &[Vec<usize>],
        side_edge: &[f64],
    ) -> Vec<usize> {
        let (window, old) = (ground.window, ground.old);
        let side = window.cells;
        let cell = FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
        let (part_of, parts) = area_parts(window, &area.inside);
        let mut has_river = vec![false; parts];
        for &c in chains.iter().flatten() {
            has_river[part_of[c] as usize] = true;
        }
        let mut coast = vec![Vec::new(); parts];
        for &i in &area.coast {
            coast[part_of[i] as usize].push(i);
        }
        let mut rim = vec![Vec::new(); parts];
        for &i in &area.rim {
            rim[part_of[i] as usize].push(i);
        }
        // The lowest place out of the area next to a cell of the side.
        let out = |i: usize| {
            (window.neighbors(i).iter())
                .filter(|&&j| j != NONE && !area.inside[j as usize])
                .fold(f64::INFINITY, |m, &j| m.min(old[j as usize]))
        };
        let reach = self.radius / cell;
        let mut outlets = area.coast.clone();
        for p in 0..parts {
            if has_river[p] {
                let lowest = |&&c: &&usize| {
                    rim[p].iter().all(|&d| {
                        let far = (d % side).abs_diff(c % side).pow(2)
                            + (d / side).abs_diff(c / side).pow(2);
                        far as f64 > reach * reach || (old[c], c) <= (old[d], d)
                    })
                };
                outlets.extend(rim[p].iter().filter(|&&c| out(c) < old[c]).filter(lowest));
                continue;
            }
            let mut open = rim[p].clone();
            open.retain(|&i| out(i) <= old[i]);
            if open.is_empty() && coast[p].is_empty() {
                let low = |&&a: &&usize, &&b: &&usize| old[a].total_cmp(&old[b]).then(a.cmp(&b));
                open.extend(rim[p].iter().min_by(low));
            }
            outlets.extend(ground.exits(&open, &coast[p], side_edge, self.radius));
        }
        outlets
    }
}

/// The window with cells `factor` times larger that covers `window`.
fn coarser(window: &Window, factor: usize) -> Window {
    let cell = window.cell * factor;
    let step = cell as i64;
    let past = window.face_size as i64 / 2 - 1;
    let first = |a: i64| {
        let mut a0 = a.div_euclid(step) * step;
        while a0 < -past {
            a0 += step;
        }
        a0
    };
    let (x0, y0) = (first(window.x0), first(window.y0));
    let span = (window.cells * window.cell) as i64;
    let end = (window.x0 + span - x0).max(window.y0 + span - y0);
    Window {
        x0,
        y0,
        cell,
        cells: (end as usize).div_ceil(cell),
        ..*window
    }
}

/// The distance of each cell to the edge of the area and to the sea, in
/// radians. It is less than zero outside the area.
fn area_edge(rings: &[Vec<V3>], window: &Window, old: &[f64], sea: f64) -> (Vec<f64>, Vec<f64>) {
    let count = old.len();
    let cell = FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
    let (to_edge, to_sea) = par::both(
        || AreaGrid::new(rings, window).distances(),
        || {
            let sea_cells: Vec<usize> = (0..count).filter(|&i| old[i] < sea).collect();
            river_distances(window, &sea_cells, &vec![true; count], cell)
        },
    );
    let edge = (to_edge.iter().zip(&to_sea))
        .map(|(&e, &d)| (e * cell).min(d - 0.5 * cell))
        .collect();
    (edge, to_edge.iter().map(|&e| e * cell).collect())
}

/// The cells of an area and its side.
struct AreaSide {
    /// The cells inside the edge with all their texels, and the rivers.
    inside: Vec<bool>,
    /// The cells next to the sea, with no cell of a river. Each is an outlet.
    coast: Vec<usize>,
    /// The other cells at the side, with no cell of a river. A cell that is
    /// not an outlet is a wall.
    rim: Vec<usize>,
}

impl AreaSide {
    fn new(
        window: &Window,
        edge: &[f64],
        chains: &[Vec<usize>],
        old: &[f64],
        sea: f64,
    ) -> AreaSide {
        let count = edge.len();
        let cell = FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
        let mut inside: Vec<bool> = edge.iter().map(|&e| e >= HALF_DIAGONAL * cell).collect();
        let mut on_chain = vec![false; count];
        for &c in chains.iter().flatten() {
            inside[c] = true;
            on_chain[c] = true;
        }
        let (mut coast, mut rim) = (Vec::new(), Vec::new());
        // The cells of the sea and the cells next to it. The cells next to the
        // sea are not inside, as their texels reach the sea.
        let wet = |j: usize| {
            old[j] < sea
                || (window.neighbors(j).iter()).any(|&k| k != NONE && old[k as usize] < sea)
        };
        for i in (0..count).filter(|&i| inside[i] && !on_chain[i]) {
            let near = window.neighbors(i);
            let mut out = near.iter().filter(|&&j| j == NONE || !inside[j as usize]);
            if out.clone().any(|&j| j != NONE && wet(j as usize)) {
                coast.push(i);
            } else if out.next().is_some() {
                rim.push(i);
            }
        }
        AreaSide { inside, coast, rim }
    }

    /// The outlets of a finer level: the coast, and for each outlet of `dirs`
    /// of the coarser level, the lowest cell of the side within `distance`
    /// cells.
    fn outlets_near(&self, window: &Window, old: &[f64], dirs: &[V3], distance: f64) -> Vec<usize> {
        let side = window.cells;
        let mut outlets = self.coast.clone();
        for &d in dirs {
            let Some((u, v)) = window.place(d) else {
                continue;
            };
            let near = |&&c: &&usize| {
                let (x, y) = ((c % side) as f64, (c / side) as f64);
                (x + 0.5 - u).hypot(y + 0.5 - v) <= distance
            };
            if self.coast.iter().any(|c| near(&c)) {
                continue;
            }
            let low = (self.rim.iter())
                .filter(near)
                .min_by(|&&a, &&b| (old[a], a).partial_cmp(&(old[b], b)).unwrap());
            if let Some(&c) = low
                && !outlets.contains(&c)
            {
                outlets.push(c);
            }
        }
        outlets
    }

    /// The cells inside that the rivers and the outlets reach.
    fn reached(&self, window: &Window, chains: &[Vec<usize>], outlets: &[usize]) -> Vec<bool> {
        let mut reached = vec![false; self.inside.len()];
        let mut stack: Vec<usize> = chains.concat();
        stack.extend(outlets);
        for &c in &stack {
            reached[c] = true;
        }
        while let Some(i) = stack.pop() {
            for j in window.neighbors(i) {
                if j != NONE && self.inside[j as usize] && !reached[j as usize] {
                    reached[j as usize] = true;
                    stack.push(j as usize);
                }
            }
        }
        reached
    }
}

/// The cells within this number of cells of the area have a place on a
/// river.
const PLACE_ROOM: usize = 3;

/// The distance from each cell to the nearest river, the river, and the
/// distance along it, in radians. A cell far from the area has no place. A cell of a river takes the place on its
/// own river.
fn river_places(
    rivers: &[River],
    chains: &[Vec<usize>],
    window: &Window,
    inside: &[bool],
    stop: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<(f64, usize, f64)>> {
    let side = window.cells;
    let count = side * side;
    let mut river_of = vec![usize::MAX; count];
    for (k, chain) in chains.iter().enumerate() {
        for &c in chain {
            river_of[c] = k;
        }
    }
    // The finer levels blend each cell of the area with the cells next to it.
    let near = |i: usize| {
        let (x, y) = (i % side, i / side);
        let span = |c: usize| c.saturating_sub(PLACE_ROOM)..(c + PLACE_ROOM + 1).min(side);
        span(y).any(|v| inside[v * side..][span(x)].contains(&true))
    };
    let place = |i: usize| {
        if !near(i) {
            return (PI, 0, 0.0);
        }
        let p = window.cell_dir(i % side, i / side);
        match river_of[i] {
            usize::MAX => nearest_river(rivers, chains, p),
            k => {
                let (d, u) = rivers[k].line.nearest(p);
                (d, k, u)
            }
        }
    };
    let mut places = vec![(0.0, 0, 0.0); count];
    par::rows(&mut places, side, |y, row| {
        if stop() {
            return;
        }
        for (x, slot) in row.iter_mut().enumerate() {
            *slot = place(y * side + x);
        }
    });
    (!stop()).then_some(places)
}

/// The window of the cells of a basin. The cell is the smallest that holds
/// the rings of the area in the window, with `MIN_RADIUS_CELLS` cells in the
/// half-width of the basin or more, and it is not larger than a cell of the
/// coarse copy. A larger area is cut at the sides of the window.
fn basin_window(rings: &[Vec<V3>], radius: f64, n: usize) -> Window {
    let center = rings_center(rings);
    let global = n / CoarseHeights::size_for(n);
    let mut cell = 1;
    loop {
        let cells = WINDOW_CELLS.min(n / cell);
        let mut window = Window::centered(center, n, cell, cells);
        // The window ends less than half a face past the face edge.
        let step = cell as i64;
        let past = (n as i64 / 2 - 1) / step * step;
        let last = n as i64 + past - (cells * cell) as i64;
        window.x0 = window.x0.clamp(-past, last);
        window.y0 = window.y0.clamp(-past, last);
        let angle = FRAC_PI_2 * cell as f64 / n as f64;
        let margin = 2.0;
        let room = |c: f64| c >= margin && c <= cells as f64 - margin;
        let fits = (rings.iter().flatten())
            .all(|&p| window.place(p).is_some_and(|(u, v)| room(u) && room(v)));
        let coarser = 2 * cell <= global && radius / (2.0 * angle) >= MIN_RADIUS_CELLS;
        if fits || !coarser {
            return window;
        }
        cell *= 2;
    }
}

/// The window of the cells of a basin with particles. The cell is the smallest that holds
/// the rings of the area in the window, with `MIN_RADIUS_CELLS` cells in the
/// half-width of the basin or more. If the half-width has enough cells, the
/// cell grows up to `CELL_KM`. It is not larger than a cell of the coarse
/// copy. A larger area is cut at the sides of the window.
fn particle_window(rings: &[Vec<V3>], radius: f64, n: usize, world_km: f64) -> Window {
    let center = rings_center(rings);
    let global = n / CoarseHeights::size_for(n);
    let make = |cell: usize| {
        let most = AREA_CELLS.min(n / cell);
        let window = Window::centered(center, n, cell, most);
        let margin = MARGIN_CELLS;
        // The largest distance of a ring from the middle, in cells.
        let half = most as f64 / 2.0;
        let reach = (rings.iter().flatten())
            .map(|&p| {
                (window.place(p)).map_or(f64::MAX, |(u, v)| (u - half).abs().max((v - half).abs()))
            })
            .fold(0.0, f64::max);
        let fits = reach + margin <= half;
        let cells = if fits {
            (2 * (reach + margin).ceil() as usize)
                .next_multiple_of(8)
                .min(most)
        } else {
            most
        };
        let mut window = Window::centered(center, n, cell, cells);
        // The window ends less than half a face past the face edge.
        let step = cell as i64;
        let past = (n as i64 / 2 - 1) / step * step;
        let last = n as i64 + past - (cells * cell) as i64;
        window.x0 = window.x0.clamp(-past, last);
        window.y0 = window.y0.clamp(-past, last);
        (window, fits)
    };
    let angle = FRAC_PI_2 / n as f64;
    let mut cell = 1;
    let (mut window, mut fits) = make(cell);
    // Larger cells take less time.
    while 2 * cell <= global {
        let size = 2.0 * cell as f64 * angle;
        let same = size * world_km <= CELL_KM && radius / size >= GOOD_RADIUS_CELLS;
        if !(same || !fits && radius / size >= MIN_RADIUS_CELLS) {
            break;
        }
        cell *= 2;
        (window, fits) = make(cell);
    }
    window
}

/// The connected parts of the cells of `mask`, with the eight neighbors of
/// each cell: the part of each cell, or `NONE` off the mask, and the number
/// of parts.
fn area_parts(window: &Window, mask: &[bool]) -> (Vec<u32>, usize) {
    let mut part_of = vec![NONE; mask.len()];
    let mut parts = 0;
    let mut stack = Vec::new();
    for start in 0..mask.len() {
        if !mask[start] || part_of[start] != NONE {
            continue;
        }
        let part = parts as u32;
        parts += 1;
        part_of[start] = part;
        stack.push(start);
        while let Some(i) = stack.pop() {
            for j in window.neighbors(i) {
                if j != NONE && mask[j as usize] && part_of[j as usize] == NONE {
                    part_of[j as usize] = part;
                    stack.push(j as usize);
                }
            }
        }
    }
    (part_of, parts)
}

/// The cells of a river, from its source to its end. Two cells
/// next to each other in the list are neighbors, and no cell is a neighbor
/// of a later cell other than the next one. Thus a loop of the line is cut
/// out.
fn chain_cells(line: &StrokeLine, window: &Window) -> Vec<usize> {
    let side = window.cells;
    let points: Vec<V3> = line.points().collect();
    let cell = FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
    let mut cells: Vec<usize> = Vec::new();
    let mut add_cell = |p: V3| {
        if let Some((x, y)) = window.cell_at(p) {
            let i = y * side + x;
            if cells.last() != Some(&i) {
                cells.push(i);
            }
        }
    };
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let steps = (angle(a, b) / (0.25 * cell)).ceil().max(1.0) as usize;
        for s in 0..steps {
            let t = s as f64 / steps as f64;
            add_cell(normalize(add(a, scale(add(b, scale(a, -1.0)), t))));
        }
    }
    add_cell(*points.last().expect("the line has points"));
    let touch = |a: usize, b: usize| {
        let (ax, ay, bx, by) = (a % side, a / side, b % side, b / side);
        ax.abs_diff(bx) <= 1 && ay.abs_diff(by) <= 1
    };
    let mut chain = vec![cells[0]];
    let mut i = 0;
    while i + 1 < cells.len() {
        let far = (i + 1..cells.len())
            .rev()
            .find(|&k| touch(cells[i], cells[k]));
        let k = far.unwrap_or(i + 1);
        if cells[k] != cells[i] {
            chain.push(cells[k]);
        }
        i = k;
    }
    chain
}

/// The rivers inside the area and on `land`, in drawn order. A river
/// with less than two points there is not used. The part of a river before
/// its first place farther than `join` from each earlier river is not used.
/// A river that then comes within `join` of an earlier river joins it, and
/// it ends at the nearest place on that river.
fn prepare_rivers(
    lines: &[StrokeLine],
    bounds: &AreaGrid,
    window: &Window,
    land: impl Fn(V3) -> bool,
    join: f64,
) -> Vec<River> {
    let mut rivers: Vec<River> = Vec::new();
    for line in lines {
        let Some(clipped) = bounds.clip(line, window, &land) else {
            continue;
        };
        // The distance to the nearest earlier river, the river, and the
        // distance along it.
        let near = |p: V3| {
            let mut best = (f64::INFINITY, 0, 0.0);
            for (k, river) in rivers.iter().enumerate() {
                let (d, u) = river.line.nearest(p);
                if d < best.0 {
                    best = (d, k, u);
                }
            }
            best
        };
        // The points of the line, and places between them no more than half
        // of `join` apart. A place between two points is not kept.
        let points: Vec<V3> = clipped.points().collect();
        let mut places = vec![(points[0], true)];
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let steps = (angle(a, b) / (0.5 * join)).ceil().max(1.0) as usize;
            for s in 1..steps {
                let t = s as f64 / steps as f64;
                places.push((normalize(add(a, scale(add(b, scale(a, -1.0)), t))), false));
            }
            places.push((b, true));
        }
        let mut river = StrokeLine::new(clipped.radius(), clipped.face_size());
        let mut joined = None;
        for &(p, point) in &places {
            let (d, k, u) = near(p);
            if river.is_empty() {
                if d > join {
                    river.push(p, 1.0);
                }
            } else if d <= join {
                river.push(rivers[k].line.at(u), 1.0);
                joined = Some((k, u));
                break;
            } else if point {
                river.push(p, 1.0);
            }
        }
        if river.len() >= 2 {
            rivers.push(River {
                line: river,
                join: joined,
            });
        }
    }
    rivers
}

/// The cells of each river of `used`, and the cell that the last cell of
/// each drains to: `OUT`, or a cell of an earlier river. A river stops at
/// its first cell on or next to a cell of an earlier river, so no two
/// rivers share a cell. A tributary that touches no earlier river drains to
/// the nearest cell of one.
fn river_chains(rivers: &[River], window: &Window, used: &[bool]) -> (Vec<Vec<usize>>, Vec<u32>) {
    let side = window.cells;
    let mut taken = vec![false; side * side];
    let (mut chains, mut ends) = (Vec::new(), Vec::new());
    for (river, &used) in rivers.iter().zip(used) {
        if !used {
            chains.push(Vec::new());
            ends.push(OUT);
            continue;
        }
        let mut chain = chain_cells(&river.line, window);
        let mut end = None;
        'cells: for m in 0..chain.len() {
            let c = chain[m];
            if taken[c] {
                chain.truncate(m);
                end = Some(c);
                break;
            }
            for &j in &window.neighbors(c) {
                if j != NONE && taken[j as usize] {
                    chain.truncate(m + 1);
                    end = Some(j as usize);
                    break 'cells;
                }
            }
        }
        if end.is_none()
            && river.join.is_some()
            && let Some(&last) = chain.last()
        {
            let distance = |i: usize| {
                let (dx, dy) = (
                    (i % side).abs_diff(last % side),
                    (i / side).abs_diff(last / side),
                );
                dx * dx + dy * dy
            };
            end = (0..side * side)
                .filter(|&i| taken[i])
                .min_by_key(|&i| distance(i));
        }
        for &c in &chain {
            taken[c] = true;
        }
        let end = match end {
            Some(e) if !chain.is_empty() => e as u32,
            _ => OUT,
        };
        chains.push(chain);
        ends.push(end);
    }
    (chains, ends)
}

/// The distance from a direction to the nearest river with cells, the
/// river, and the distance along it, in radians. With no river, the distance
/// is π.
fn nearest_river(rivers: &[River], chains: &[Vec<usize>], p: V3) -> (f64, usize, f64) {
    let mut best = (PI, 0, 0.0);
    for (k, river) in rivers.iter().enumerate() {
        if chains[k].is_empty() {
            continue;
        }
        let (d, u) = river.line.nearest(p);
        if d < best.0 {
            best = (d, k, u);
        }
    }
    best
}

/// Makes a river go down at each cell. A tributary ends above the cell of
/// the river that it joins.
fn downhill_one(levels: &mut [f64], chain: &[usize], end: u32) {
    let Some(&last) = chain.last() else {
        return;
    };
    if end != OUT {
        levels[last] = levels[last].max(levels[end as usize] + RIVER_STEP);
    }
    for k in (0..chain.len() - 1).rev() {
        levels[chain[k]] = levels[chain[k]].max(levels[chain[k + 1]] + RIVER_STEP);
    }
}

fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A fractal noise of a direction, from about -1 to 1, with features of
/// `size` radians and two smaller octaves.
pub(crate) fn fractal(p: V3, size: f64, seed: u32) -> f64 {
    (0..3)
        .map(|k| {
            let scale_k = f64::from(1u32 << k);
            let salt = seed.wrapping_add(0x9e37 * (k + 7));
            noise3x(scale(p, scale_k / size), salt) / scale_k
        })
        .sum::<f64>()
        / 1.75
}

/// The noise of the flow of each cell of a window, or none with no
/// branching.
fn flow_noises(window: &Window, branching: f64, seed: u32) -> Vec<f32> {
    if branching <= 0.0 {
        return Vec::new();
    }
    let side = window.cells;
    let cell = FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
    par::cells(side * side, |i| {
        flow_noise(window.cell_dir(i % side, i / side), cell, seed)
    })
}

/// The cells of one level of a basin.
struct Level {
    window: Window,
    inside: Vec<bool>,
    /// The cells of each river, from its source to its end.
    chains: Vec<Vec<usize>>,
    /// The cell that the last cell of each river drains to: `OUT`, or a cell
    /// of an earlier river.
    ends: Vec<u32>,
    /// The other cells where the water leaves the area. They keep the old
    /// ground.
    outlets: Vec<usize>,
    /// The nearest river to each cell.
    near: Vec<usize>,
    /// The distance of each cell to the nearest river, and the distance
    /// along that river of the nearest place, in radians.
    distance: Vec<f64>,
    along: Vec<f64>,
    /// The distance of each cell to the edge of the area, in radians. It is
    /// less than zero outside the area.
    edge: Vec<f64>,
    /// The distance of each cell to the side of the area, not to the sea.
    side_edge: Vec<f64>,
    rain: Vec<f64>,
    /// The level of each cell before the basin.
    old: Vec<f64>,
    levels: Vec<f64>,
    /// The height of the relief at each cell.
    relief: Vec<f64>,
    /// The water of the smallest channel of the level, in steradians of even
    /// rain.
    gully: f64,
    /// The height of the level of each river above its bed at each distance
    /// along the river.
    lifts: Vec<Vec<(f64, f64)>>,
    /// The cells of the large channels of the coarser level. They keep
    /// their levels, and the erosion fronts of this level start at them.
    frozen: Vec<usize>,
    /// The deposit on the bed of each river cell, from this level and the
    /// coarser levels.
    bed: Vec<f64>,
    /// The level of the sea.
    sea: f64,
    seed: u32,
    /// The branching, and the noise of the flow of each cell. The noise is
    /// empty with no branching.
    branching: f64,
    noise: Vec<f32>,
    /// The first flow of `evolve`, if it is there.
    first: Option<Routing>,
}

impl Level {
    /// The level on `window`, a grid of smaller cells. It takes the change of
    /// this level, and rough ground of `part` of the height of the relief.
    /// `rough` gives the rough ground of a direction and a size, from about
    /// -1 to 1.
    fn finer(
        &self,
        basin: &Basin,
        window: Window,
        part: f64,
        rough: impl Fn(V3, f64) -> f64 + Sync,
    ) -> Level {
        let (side, coarse) = (window.cells, self.window.cells);
        let ratio = self.window.cell as f64 / window.cell as f64;
        let shift = |a: i64, b: i64| (a - b) as f64 / self.window.cell as f64;
        let (sx, sy) = (
            shift(window.x0, self.window.x0),
            shift(window.y0, self.window.y0),
        );
        // The place of a cell in the cells of this level.
        let count = side * side;
        let place = |i: usize| {
            let (x, y) = ((i % side) as f64 + 0.5, (i / side) as f64 + 0.5);
            (sx + x / ratio, sy + y / ratio)
        };
        let up = |field: &[f64]| -> Vec<f64> {
            par::cells(count, |i| {
                let (u, v) = place(i);
                bilinear(field, coarse, u, v)
            })
        };
        let change: Vec<f64> = (0..coarse * coarse)
            .map(|i| {
                if self.inside[i] {
                    self.levels[i] - self.old[i]
                } else {
                    0.0
                }
            })
            .collect();
        let cell = FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
        std::thread::scope(|scope| {
            // Only the stream-power erosion keeps the channels of this level.
            let routing = (basin.spec.particles.is_none())
                .then(|| scope.spawn(|| self.route_with(self.gully / self.unit())));
            let change = up(&change);
            let distance = up(&self.distance);
            let mut along = up(&self.along);
            let edge = up(&self.edge);
            let side_edge = up(&self.side_edge);
            let relief = up(&self.relief);
            let last = coarse as i64 - 1;
            let mut near: Vec<usize> = par::cells(count, |i| {
                let (u, v) = place(i);
                let at = |a: f64| (a.floor() as i64).clamp(0, last) as usize;
                self.near[at(v) * coarse + at(u)]
            });
            let used: Vec<bool> = self.chains.iter().map(|c| !c.is_empty()).collect();
            let (chains, ends) = river_chains(basin.rivers, &window, &used);
            let old: Vec<f64> = WindowHeights::new(basin.map, window)
                .levels
                .iter()
                .map(|&l| f64::from(l))
                .collect();
            // The outlets stay at the places of the outlets of this level.
            let coarse_outlets: Vec<V3> = (self.outlets.iter())
                .map(|&o| self.window.cell_dir(o % coarse, o / coarse))
                .collect();
            let area = AreaSide::new(&window, &edge, &chains, &old, basin.sea);
            let outlets = area.outlets_near(&window, &old, &coarse_outlets, ratio + 1.0);
            let inside = area.reached(&window, &chains, &outlets);
            // The rough ground is a part of the relief near each cell, so it seeds
            // gullies at the scale of the cells.
            let base: Vec<f64> = (0..side * side).map(|i| old[i] + change[i]).collect();
            let mut levels: Vec<f64> = par::cells(side * side, |i| {
                if !inside[i] {
                    return old[i];
                }
                let near = window.neighbors(i).into_iter().filter(|&j| j != NONE);
                let (low, high) = near.fold((base[i], base[i]), |(lo, hi), j| {
                    (lo.min(base[j as usize]), hi.max(base[j as usize]))
                });
                let p = window.cell_dir(i % side, i / side);
                base[i] + part * (high - low) * rough(p, 2.0 * cell)
            });
            // The finer levels add channels with less water, by the Erosion
            // setting, down to `GULLY_CELLS` cells.
            let unit = window.solid_angle(side / 2 * side + side / 2);
            let cells = GULLY_CELLS * GULLY_RANGE.powf(1.0 - 2.0 * basin.spec.erosion);
            let gully = (self.gully / STAGE).max(cells * unit).min(basin.min_area);
            // Each river keeps the profile of the coarser level, and its cut
            // stays at or below the lowest old ground upstream of it. The deposit
            // on its bed lies on top. A tributary ends above the river that it
            // joins.
            let mut bed = vec![0.0; side * side];
            for (k, chain) in chains.iter().enumerate() {
                if chain.is_empty() {
                    continue;
                }
                let profile = self.profile_of(k, &|_, c| self.levels[c] - self.bed[c]);
                let deposit = self.profile_of(k, &|_, c| self.bed[c]);
                let mut low = f64::MAX;
                for &c in chain {
                    // The place along the river. Near another river, the
                    // coarser cells hold the places along that river.
                    let (u, v) = place(c);
                    if bilinear_cells(coarse, u, v)
                        .iter()
                        .any(|&j| self.near[j] != k)
                    {
                        let p = window.cell_dir(c % side, c / side);
                        along[c] = basin.rivers[k].line.nearest(p).1;
                    }
                    near[c] = k;
                    let around = window.neighbors(c);
                    let around = around
                        .iter()
                        .filter(|&&j| j != NONE)
                        .map(|&j| old[j as usize]);
                    low = low.min(around.fold(old[c], f64::min));
                    let lift = profile_at(&self.lifts[k], along[c]);
                    bed[c] = profile_at(&deposit, along[c]);
                    levels[c] =
                        profile_at(&profile, along[c]).min(low.max(self.sea) + lift) + bed[c];
                }
                downhill_one(&mut levels, chain, ends[k]);
            }
            // The large channels of this level keep their levels on the finer
            // level: in each of their cells, the finer cell with the lowest
            // ground.
            let mut frozen = Vec::new();
            if let Some(routing) = routing {
                let routing = routing.join().expect("a worker thread panicked");
                let threshold = FROZEN * self.gully / self.unit();
                let mut best: Vec<usize> = vec![usize::MAX; coarse * coarse];
                for i in (0..side * side).filter(|&i| inside[i]) {
                    let (u, v) = place(i);
                    if u < 0.0 || v < 0.0 || u >= coarse as f64 || v >= coarse as f64 {
                        continue;
                    }
                    let c = v as usize * coarse + u as usize;
                    if !self.inside[c] || routing.is_river(c) || routing.water[c] < threshold {
                        continue;
                    }
                    if best[c] == usize::MAX || base[i] < base[best[c]] {
                        best[c] = i;
                    }
                }
                let on_chain: std::collections::HashSet<usize> =
                    chains.iter().flatten().copied().collect();
                for &i in best.iter().filter(|&&i| i != usize::MAX) {
                    if !on_chain.contains(&i) && !outlets.contains(&i) {
                        levels[i] = base[i];
                        frozen.push(i);
                    }
                }
            }
            for &o in &outlets {
                levels[o] = old[o];
            }
            Level {
                window,
                inside,
                chains,
                ends,
                outlets,
                near,
                distance,
                along,
                edge,
                rain: up(&self.rain),
                old,
                levels,
                relief,
                gully,
                lifts: self.lifts.clone(),
                side_edge,
                frozen,
                bed,
                sea: self.sea,
                seed: self.seed,
                branching: self.branching,
                noise: flow_noises(&window, self.branching, self.seed),
                first: None,
            }
        })
    }

    /// The level on the same cells with channels of `STAGE` times less
    /// water, down to the smallest channel of the Erosion setting. The
    /// channels of this level keep their levels.
    fn stage(self, basin: &Basin) -> Level {
        let unit = self.unit();
        let cells = GULLY_CELLS * GULLY_RANGE.powf(1.0 - 2.0 * basin.spec.erosion);
        let gully = (self.gully / STAGE).max(cells * unit);
        let (levels, frozen, first) = std::thread::scope(|scope| {
            let routing = scope.spawn(|| self.route_with(self.gully / unit));
            // Rough ground of the size of a few cells turns the new channels.
            let side = self.window.cells;
            let mut levels = self.levels.clone();
            {
                let fixed = (self.chains.iter().flatten()).chain(&self.outlets).copied();
                let salt = crate::flow::mix(self.seed ^ gully.to_bits() as u32);
                let mut free = self.inside.clone();
                for c in fixed {
                    free[c] = false;
                }
                let rough = par::cells(levels.len(), |i| {
                    if !free[i] {
                        return 0.0;
                    }
                    let near = self.window.neighbors(i).into_iter().filter(|&j| j != NONE);
                    let (low, high) = near.fold((self.levels[i], self.levels[i]), |(lo, hi), j| {
                        (
                            lo.min(self.levels[j as usize]),
                            hi.max(self.levels[j as usize]),
                        )
                    });
                    let p = self.window.cell_dir(i % side, i / side);
                    let cell = FRAC_PI_2 * self.window.cell as f64 / self.window.face_size as f64;
                    STAGE_ROUGH * (high - low) * fractal(p, 3.0 * cell, salt) * basin.gap(p)
                });
                for i in (0..levels.len()).filter(|&i| free[i]) {
                    levels[i] += rough[i];
                }
            }
            let first = self.first_route(basin, &levels, gully);
            let routing = routing.join().expect("a worker thread panicked");
            let threshold = FROZEN * self.gully / unit;
            let frozen = (0..self.levels.len())
                .filter(|&i| {
                    self.inside[i]
                        && routing.is_routed(i)
                        && !routing.is_river(i)
                        && routing.channel[i]
                        && routing.water[i] >= threshold
                })
                .collect();
            (levels, frozen, first)
        });
        Level {
            levels,
            gully,
            frozen,
            first: Some(first),
            ..self
        }
    }

    /// Whether `stage` makes smaller channels.
    fn has_stage(&self, basin: &Basin) -> bool {
        let cells = GULLY_CELLS * GULLY_RANGE.powf(1.0 - 2.0 * basin.spec.erosion);
        self.gully > 1.01 * cells * self.unit()
    }

    /// The solid angle of the middle cell, the unit of the water.
    fn unit(&self) -> f64 {
        let side = self.window.cells;
        self.window.solid_angle(side / 2 * side + side / 2)
    }

    /// The water of each cell of the area, in units of the middle cell of
    /// even rain.
    fn water(&self) -> Vec<f64> {
        let unit = self.unit();
        par::cells(self.levels.len(), |i| {
            if !self.inside[i] {
                return 0.0;
            }
            self.window.solid_angle(i) / unit * self.rain[i]
        })
    }

    /// The water of the smallest tributary, in the units of `water`.
    fn channel_water(&self, basin: &Basin) -> f64 {
        basin.min_area / self.unit()
    }

    fn area(&self) -> Area<'_> {
        Area {
            window: &self.window,
            inside: &self.inside,
            chains: &self.chains,
            ends: &self.ends,
            outlets: &self.outlets,
        }
    }

    /// The flow of the water on the levels.
    fn route(&self, basin: &Basin) -> Routing {
        self.route_with(self.channel_water(basin))
    }

    /// The flow of the water on the levels, with channels from `channel`
    /// water.
    fn route_with(&self, channel: f64) -> Routing {
        let mut routing = Routing::new(self.levels.len());
        let water = self.water();
        self.route_into(&mut routing, &self.levels, &water, channel);
        routing
    }

    /// The flow of the water on `levels` at the start of `evolve`, with
    /// `gully` as the water of the smallest channel.
    fn first_route(&self, basin: &Basin, levels: &[f64], gully: f64) -> Routing {
        // The smallest channels need more or less water from place to
        // place, by up to `GULLY_VARY` times, so the gullies are denser in
        // some places than in others.
        let channel_scale: Vec<f64> = par::cells(self.levels.len(), |i| {
            if !self.inside[i] {
                return 1.0;
            }
            let side = self.window.cells;
            let p = self.window.cell_dir(i % side, i / side);
            let seed = self.seed ^ SALT_GULLY;
            let n = noise3x(scale(p, 1.5 / basin.radius), seed)
                + 0.5 * noise3x(scale(p, 3.0 / basin.radius), seed.wrapping_add(1));
            GULLY_VARY.powf((n / 0.75).clamp(-1.0, 1.0))
        });
        let mut routing = Routing::new(levels.len());
        routing.channel_scale = channel_scale;
        self.route_into(&mut routing, levels, &self.water(), gully / self.unit());
        routing
    }

    /// Routes the water on `levels` plus the noise of the flow.
    fn route_into(&self, routing: &mut Routing, levels: &[f64], water: &[f64], channel: f64) {
        let area = self.area();
        let noise = (&self.noise[..], self.branching);
        let seeds = area.seeds();
        route_branching(
            &area, routing, &seeds, levels, noise, water, channel, self.seed,
        );
    }

    /// Runs `steps` steps of uplift, stream-power erosion, deposition, and
    /// hillslope diffusion over `time` units of model time. The rivers keep
    /// their levels. Only the deposits rise above the levels at the start,
    /// and with no uplift, no cell rises above the old ground.
    fn evolve(
        &mut self,
        basin: &Basin,
        steps: usize,
        time: f64,
        front: f64,
        stop: &dyn Fn() -> bool,
    ) -> Option<()> {
        if time <= 0.0 || steps == 0 {
            return Some(());
        }
        let channel_water = self.gully / self.unit();
        let water = self.water();
        // An erosion front moves up a channel by χ = Σ L / A^m in a time of
        // χ / K (Whipple and Tucker 1999), so K makes the fronts reach the
        // channel cells with χ below the part `front` of them in `time`: those
        // channels cut down to graded profiles, and the divides keep the start
        // surface. Hillslopes erode less, so the valleys stay narrow.
        let routing = match self.first.take() {
            Some(routing) => routing,
            None => self.first_route(basin, &self.levels, self.gully),
        };
        let mut chi = vec![0.0; self.levels.len()];
        let mut chis = Vec::new();
        let mut frozen = vec![false; self.levels.len()];
        for &c in &self.frozen {
            frozen[c] = true;
        }
        for &i in &routing.order {
            let i = i as usize;
            if routing.is_river(i) || frozen[i] {
                continue;
            }
            let links = routing.links(i);
            if let Some(link) = links.iter().max_by(|a, b| a.weight.total_cmp(&b.weight)) {
                let below = if link.to == OUT {
                    0.0
                } else {
                    chi[link.to as usize]
                };
                chi[i] = below + link.run / routing.water[i].powf(AREA_EXPONENT);
                chis.push(chi[i]);
            }
        }
        let place = ((chis.len() as f64 * front) as usize).min(chis.len().saturating_sub(1));
        let k = if chis.is_empty() {
            1.0
        } else {
            *chis.select_nth_unstable_by(place, f64::total_cmp).1
        } / time;
        let creep = CREEP_CELLS;
        let diffusion = creep * creep * CREEP_YOUNG * CREEP_AGE.powf(basin.spec.age) / time;
        let rivers = self.levels.clone();
        let cell = FRAC_PI_2 * self.window.cell as f64 / self.window.face_size as f64;
        let band = UPLIFT_FADE * basin.radius - 0.5 * cell;
        let mut pinned: Vec<usize> = (0..self.levels.len())
            .filter(|&i| self.inside[i] && self.side_edge[i] < band && !frozen[i])
            .collect();
        pinned.extend(&self.frozen);
        // The uplift during the run grades the cut channels: behind an
        // erosion front, a channel rises from its outlet with χ, to the
        // start surface at the front (Whipple and Tucker 1999). The uplift
        // of a cell is its height above the river or outlet that it drains
        // to, over the time, and no cell rises above its start level.
        let mut end = self.levels.clone();
        for &i in &routing.order {
            let i = i as usize;
            if !routing.is_river(i)
                && !frozen[i]
                && let Some(r) = routing.primary(i)
                && r != OUT
            {
                end[i] = end[r as usize];
            }
        }
        let rise = par::cells(end.len(), |i| (self.levels[i] - end[i]).max(0.0));
        let rise = blur(&rise, &self.inside, self.window.cells, 1);
        let uplift: Vec<f64> = par::cells(rise.len(), |i| GRADE * rise[i] / time);
        // Hard and soft rock: a smooth noise of about the half-width and one
        // smaller octave changes the erodibility by up to `ROCK` times.
        let side = self.window.cells;
        let rock: Vec<f64> = par::cells(self.levels.len(), |i| {
            if !self.inside[i] {
                return 1.0;
            }
            let p = self.window.cell_dir(i % side, i / side);
            let seed = self.seed ^ SALT_ROCK;
            let n = noise3x(scale(p, 1.0 / basin.radius), seed)
                + 0.5 * noise3x(scale(p, 2.0 / basin.radius), seed.wrapping_add(1));
            ROCK.powf((n / 0.75).clamp(-1.0, 1.0))
        });
        let old = &self.old;
        // With no uplift, no cell rises above the old ground.
        let lower =
            (!basin.spec.uplift).then(|| par::cells(old.len(), |i| self.levels[i].min(old[i])));
        let side: Vec<f64> = par::cells(old.len(), |i| old[i].max(self.sea));
        let unit = self.unit();
        let cell_area: Vec<f64> = par::cells(self.levels.len(), |i| {
            if !self.inside[i] {
                return 1.0;
            }
            self.window.solid_angle(i) / unit
        });
        let run = Evolution {
            rivers: &rivers,
            uplift: &uplift,
            water: &water,
            cell_area: &cell_area,
            channel_water,
            erodibility: k,
            hill_erodibility: k * HILL,
            deposition: basin.spec.deposition,
            diffusion,
            dt: time / steps as f64,
            steps,
            seed: self.seed,
            ceiling: Some(lower.as_ref().unwrap_or(&rivers)),
            top: (!basin.spec.uplift).then_some(old.as_slice()),
            side: Some(&side),
            pinned: &pinned,
            rock: Some(&rock),
            noise: &self.noise,
            branching: self.branching,
        };
        let area = Area {
            window: &self.window,
            inside: &self.inside,
            chains: &self.chains,
            ends: &self.ends,
            outlets: &self.outlets,
        };
        // The run starts with the same levels and the same channels, so its
        // first flow is this flow.
        evolve(&area, &run, routing, true, &mut self.levels, stop)?;
        // The deposit raises the beds of the rivers from their levels at the
        // start.
        let mut seen = vec![false; self.levels.len()];
        for &c in self.chains.iter().flatten() {
            if !std::mem::replace(&mut seen[c], true) {
                self.bed[c] += self.levels[c] - rivers[c];
            }
        }
        Some(())
    }

    /// Erodes the area with particles of water, for the time of the Age
    /// setting. The particles start on the streams of the network.
    fn erode(
        &mut self,
        basin: &Basin,
        device: Option<Arc<dyn RunWater>>,
        stop: &dyn Fn() -> bool,
    ) -> Option<()> {
        let (side, spec) = (self.window.cells, basin.spec);
        let settings = spec.particles.unwrap_or_default();
        let count = side * side;
        let km2 = spec.world_km * spec.world_km;
        let size = (self.unit() * km2).sqrt();
        let cell_km = size.max(MODEL_CELL_KM);
        let elevation = basin.map.elevation();
        let per_level = elevation.meters_per_level();
        let meters = |level: f64| (elevation.min + level * per_level) as f32;

        // The particles take a cell at sea level as the sea, so the land stays
        // above it.
        let shore = meters(self.sea) + SHORE_M;
        let level = par::cells(count, |i| {
            let level = meters(self.levels[i]);
            if self.inside[i] && self.old[i] >= self.sea {
                level.max(shore)
            } else {
                level
            }
        });
        let mut water = Particles::new(level, side, cell_km as f32, self.seed);
        water.set_device(device.clone());
        water.set_settings(settings);
        let fade = PARTICLE_FADE * basin.radius;
        water.set_weight(par::cells(count, |i| {
            if !self.inside[i] || self.old[i] < self.sea {
                return 0.0;
            }
            smoothstep(self.side_edge[i] / fade) as f32
        }));
        // The trench along the drawn rivers holds the water on their lines. It
        // does not change the ground.
        if self.chains.iter().any(|chain| !chain.is_empty()) {
            let half = TRENCH_CELLS * cell_km;
            water.set_noise(par::cells(count, |i| {
                let across = self.distance[i] * spec.world_km / (TRENCH_CELLS * size);
                (-TRENCH_SLOPE * half / (1.0 + across * across)) as f32
            }));
        }
        water.start_on(&self.streams(basin, cell_km));
        let steps = (basin_time(spec.age) / f64::from(settings.time)).round() as usize;
        for _ in 0..steps {
            if stop() {
                break;
            }
            water.step();
        }
        if let Some(device) = device {
            device.release();
        }
        if stop() {
            return None;
        }

        let ground = water.level();
        let old = &self.old;
        let (inside, before) = (&self.inside, &self.levels);
        let levels = par::cells(count, |i| {
            if !inside[i] {
                return before[i];
            }
            let level = (f64::from(ground[i]) - elevation.min) / per_level;
            if spec.uplift {
                level
            } else {
                level.min(old[i])
            }
        });
        // A drawn river has the lowest ground next to its line, and it is not
        // above its profile from before the erosion.
        let beds: Vec<Vec<f64>> = (self.chains.iter())
            .map(|chain| {
                let low = |&c: &usize| {
                    let near = self.window.neighbors(c).into_iter();
                    near.filter(|&j| j != NONE && self.inside[j as usize])
                        .fold(before[c].min(levels[c]), |low, j| {
                            low.min(levels[j as usize])
                        })
                };
                chain.iter().map(low).collect()
            })
            .collect();
        self.levels = levels;
        for ((chain, bed), &end) in self.chains.iter().zip(&beds).zip(&self.ends) {
            for (&c, &bed) in chain.iter().zip(bed) {
                self.levels[c] = bed;
            }
            downhill_one(&mut self.levels, chain, end);
        }
        // The water of the particles leaves at each low place of the side.
        let mut on_chain = vec![false; count];
        for &c in self.chains.iter().flatten() {
            on_chain[c] = true;
        }
        self.outlets = (0..count)
            .filter(|&i| self.inside[i] && !on_chain[i])
            .filter(|&i| {
                let out = |&j: &u32| {
                    j == NONE || !self.inside[j as usize] && self.old[j as usize] <= self.levels[i]
                };
                self.window.neighbors(i).iter().any(out)
            })
            .collect();
        Some(())
    }

    /// The streams of the network on cells of `cell_km`, for the first maps of
    /// the particles.
    fn streams(&self, basin: &Basin, cell_km: f64) -> Vec<Stream> {
        let side = self.window.cells;
        let routing = self.route(basin);
        let place = |i: usize| [(i % side) as f32 + 0.5, (i / side) as f32 + 0.5];
        (0..self.levels.len())
            .filter_map(|i| {
                let to = routing.primary(i).filter(|&to| to != OUT)?;
                let (at, to) = (place(i), place(to as usize));
                Some(Stream {
                    at,
                    way: [to[0] - at[0], to[1] - at[1]],
                    area: (routing.water[i] * cell_km * cell_km) as f32,
                })
            })
            .collect()
    }

    /// The level of river `k` at each distance along its line, in the order
    /// of the line.
    fn profile(&self, k: usize) -> Vec<(f64, f64)> {
        self.profile_of(k, &|_, c| self.levels[c])
    }

    /// A level of river `k` at each distance along its line, from the place
    /// in the chain and the cell.
    fn profile_of(&self, k: usize, level: &dyn Fn(usize, usize) -> f64) -> Vec<(f64, f64)> {
        let mut furthest = f64::MIN;
        (self.chains[k].iter().enumerate())
            .map(|(m, &c)| {
                furthest = furthest.max(self.along[c]);
                (furthest, level(m, c))
            })
            .collect()
    }

    /// Flattens the floors of the valleys of the low, gentle streams with
    /// `min_water` water or more. The stream with the most water has a floor
    /// of `width` cells, and a floor narrows with the square root of the
    /// water. The ground near a stream goes down toward the level of the
    /// stream.
    fn floors(&mut self, routing: &Routing, width: f64, min_water: f64) {
        let water = &routing.water;
        let count = self.levels.len();
        let streams: Vec<usize> = (0..count)
            .filter(|&i| self.inside[i] && water[i] >= min_water)
            .collect();
        let most = streams.iter().map(|&i| water[i]).fold(min_water, f64::max);
        let drop = |i: usize| match routing.primary(i) {
            Some(r) if r != OUT => (self.levels[i] - self.levels[r as usize]).max(0.0),
            _ => 0.0,
        };
        let lowest = streams
            .iter()
            .map(|&i| self.levels[i])
            .fold(f64::MAX, f64::min);
        let highest = (0..count)
            .filter(|&i| self.inside[i])
            .map(|i| self.levels[i])
            .fold(f64::MIN, f64::max);
        let range = (highest - lowest).max(f64::MIN_POSITIVE);
        let mean_drop = streams.iter().map(|&i| drop(i)).sum::<f64>() / streams.len().max(1) as f64;
        let mut near = vec![(f64::INFINITY, 0.0, 0.0); count];
        let mut heap = BinaryHeap::new();
        let mut pushes = 0u32;
        for &i in &streams {
            let low = 1.0 - smoothstep((self.levels[i] - lowest) / range / FLOOR_LOW);
            let gentle =
                1.0 - smoothstep(drop(i) / (FLOOR_GENTLE * mean_drop).max(f64::MIN_POSITIVE));
            let w = width * (water[i] / most).sqrt() * low * gentle;
            if w <= 0.5 {
                continue;
            }
            near[i] = (0.0, self.levels[i], w);
            heap.push(Low(0.0, pushes, i));
            pushes += 1;
        }
        while let Some(Low(d, _, i)) = heap.pop() {
            if d > near[i].0 {
                continue;
            }
            let (_, level, w) = near[i];
            for (k, &j) in self.window.neighbors(i).iter().enumerate() {
                if j == NONE || !self.inside[j as usize] {
                    continue;
                }
                let dj = d + if k < 4 { 1.0 } else { SQRT_2 };
                if dj < w && dj < near[j as usize].0 {
                    near[j as usize] = (dj, level, w);
                    heap.push(Low(dj, pushes, j as usize));
                    pushes += 1;
                }
            }
        }
        for i in (0..count).filter(|&i| self.inside[i] && !routing.is_river(i)) {
            let (d, level, w) = near[i];
            if d.is_finite() && self.levels[i] > level {
                // The floor is flat over half its width, and the valley side
                // rises beyond it.
                let rise = smoothstep((2.0 * d / w - 1.0).max(0.0));
                self.levels[i] = level + (self.levels[i] - level) * rise;
            }
        }
    }

    /// Gives each cell of the area a path down to a river or an outlet. A
    /// flood from the rivers and the outlets takes the cells of the area from the lowest up. With `raise`,
    /// a cell that is not above the cell that the flood came from rises
    /// above it. Else the cells on the way of the flood back from it go down
    /// below it, so the path falls out of the hollow.
    fn drain(&mut self, raise: bool) {
        let count = self.levels.len();
        let mut parent = vec![usize::MAX; count];
        let mut done = vec![false; count];
        let mut fixed = vec![false; count];
        let mut heap = BinaryHeap::new();
        let mut pushes = 0u32;
        for &c in self.chains.iter().flatten().chain(&self.outlets) {
            fixed[c] = true;
            done[c] = true;
            heap.push(Low(self.levels[c], pushes, c));
            pushes += 1;
        }
        while let Some(Low(_, _, c)) = heap.pop() {
            for &j in &self.window.neighbors(c) {
                if j == NONE || done[j as usize] || !self.inside[j as usize] {
                    continue;
                }
                let j = j as usize;
                done[j] = true;
                parent[j] = c;
                if raise {
                    self.levels[j] = self.levels[j].max(self.levels[c] + RIVER_STEP);
                } else {
                    let mut below = self.levels[j];
                    let mut k = c;
                    while !fixed[k] && self.levels[k] >= below {
                        below -= RIVER_STEP;
                        self.levels[k] = below;
                        k = parent[k];
                    }
                }
                heap.push(Low(self.levels[j], pushes, j));
                pushes += 1;
            }
        }
    }

    /// Puts up to `count` lakes on the streams with `min_water` water or
    /// more. A lake stands behind a dam across its stream. The dam raises the
    /// ground near a place on the stream to a level above the stream, so the
    /// valley above the dam holds water. The dam is not above the ground on
    /// the two sides of the stream, and a place with low sides gets no dam.
    fn lakes(&mut self, routing: &Routing, count: usize, density: f64, min_water: f64, seed: u32) {
        if count == 0 {
            return;
        }
        let side = self.window.cells;
        let cell = FRAC_PI_2 * self.window.cell as f64 / self.window.face_size as f64;
        let dir = |i: usize| self.window.cell_dir(i % side, i / side);
        let random = |i: usize, k: u32| {
            let h = hash(i as u32, k, 0, seed);
            f64::from(h) / f64::from(u32::MAX)
        };
        let dam = (LAKE_DAM * density).max(3.0 * cell);
        let mut places: Vec<usize> = (0..side * side)
            .filter(|&i| self.inside[i] && routing.water[i] >= min_water)
            .filter(|&i| self.distance[i] > LAKE_GAP * density && self.edge[i] > LAKE_GAP * density)
            .collect();
        places.sort_by(|&a, &b| random(a, 1).total_cmp(&random(b, 1)));
        let reach = (dam / cell).ceil() as i64 + 1;
        // The highest ground on both sides of a place: for each line through
        // it, the lower of the highest cells of the two sides within the dam.
        let walls = |i: usize| {
            let (x, y) = ((i % side) as i64, (i / side) as i64);
            let highest = |dx: i64, dy: i64| {
                (1..reach)
                    .map(|k| (x + k * dx, y + k * dy))
                    .take_while(|&(u, v)| u.min(v) >= 0 && u.max(v) < side as i64)
                    .map(|(u, v)| v as usize * side + u as usize)
                    .take_while(|&j| self.inside[j] && angle(dir(i), dir(j)) < dam)
                    .fold(f64::MIN, |m, j| m.max(self.levels[j]))
            };
            [(1, 0), (0, 1), (1, 1), (1, -1)]
                .map(|(dx, dy)| highest(dx, dy).min(highest(-dx, -dy)))
                .into_iter()
                .fold(f64::MIN, f64::max)
        };
        let mut dams: Vec<(usize, f64)> = Vec::new();
        for &i in &places {
            if dams.len() == count {
                break;
            }
            if dams
                .iter()
                .any(|&(j, _)| angle(dir(i), dir(j)) < LAKE_SPACING * density)
            {
                continue;
            }
            let height = LAKE_DEPTH * self.relief[i] * (0.5 + random(i, 2));
            let wall = walls(i) - self.levels[i];
            if wall >= LAKE_WALL * height {
                dams.push((i, self.levels[i] + height.min(wall)));
            }
        }
        for &(d, crest) in &dams {
            let (x, y) = ((d % side) as i64, (d / side) as i64);
            for v in (y - reach).max(0)..=(y + reach).min(side as i64 - 1) {
                for u in (x - reach).max(0)..=(x + reach).min(side as i64 - 1) {
                    let i = v as usize * side + u as usize;
                    if !self.inside[i] {
                        continue;
                    }
                    let t = angle(dir(i), dir(d)) / dam;
                    if t < 1.0 {
                        let lift = crest - (crest - self.levels[i]) * smoothstep(t);
                        self.levels[i] = self.levels[i].max(lift);
                    }
                }
            }
        }
    }
}

/// The level of a profile of a river at a distance along its line.
fn profile_at(profile: &[(f64, f64)], u: f64) -> f64 {
    match profile.partition_point(|point| point.0 < u) {
        0 => profile[0].1,
        k if k == profile.len() => profile[k - 1].1,
        k => {
            let (a, b) = (profile[k - 1], profile[k]);
            let t = if b.0 > a.0 {
                (u - a.0) / (b.0 - a.0)
            } else {
                1.0
            };
            a.1 + (b.1 - a.1) * t
        }
    }
}

/// The rings of the area of a basin on the cells of a window: their lines in
/// cells, and for each cell the lines near it.
struct AreaGrid {
    side: usize,
    lines: Vec<[f64; 4]>,
    bins: Vec<Vec<u32>>,
}

/// The lines of a bin of `AreaGrid` are the lines that come nearer to the
/// cell than this number of cells.
const OUTLINE_REACH: f64 = 2.0;

impl AreaGrid {
    fn new(rings: &[Vec<V3>], window: &Window) -> AreaGrid {
        let side = window.cells;
        let cell = FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
        // The lines are short, so they are straight in the cells of the
        // window. Each ring closes on itself.
        let mut lines: Vec<[f64; 4]> = Vec::new();
        for ring in rings {
            let mut places = Vec::new();
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                let steps = (angle(a, b) / (0.5 * cell)).ceil().max(1.0) as usize;
                for s in 0..steps {
                    let t = s as f64 / steps as f64;
                    if let Some(place) =
                        window.place(normalize(add(a, scale(add(b, scale(a, -1.0)), t))))
                    {
                        places.push(place);
                    }
                }
            }
            lines.extend((0..places.len()).map(|k| {
                let (a, b) = (places[k], places[(k + 1) % places.len()]);
                [a.0, a.1, b.0, b.1]
            }));
        }
        let mut bins = vec![Vec::new(); side * side];
        let last = side as f64 - 1.0;
        for (k, l) in lines.iter().enumerate() {
            let span = |a: f64, b: f64| {
                let from = (a.min(b) - OUTLINE_REACH).floor().clamp(0.0, last) as usize;
                let to = (a.max(b) + OUTLINE_REACH).floor().clamp(0.0, last) as usize;
                from..=to
            };
            for y in span(l[1], l[3]) {
                for x in span(l[0], l[2]) {
                    bins[y * side + x].push(k as u32);
                }
            }
        }
        AreaGrid { side, lines, bins }
    }

    /// The distance from a place to a line, in cells.
    fn distance_to(&self, k: u32, u: f64, v: f64) -> f64 {
        let [ax, ay, bx, by] = self.lines[k as usize];
        let (dx, dy) = (bx - ax, by - ay);
        let len = dx * dx + dy * dy;
        let t = if len > 0.0 {
            (((u - ax) * dx + (v - ay) * dy) / len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (u - ax - t * dx).hypot(v - ay - t * dy)
    }

    /// The nearest line to a place and its distance, in cells, if a line is
    /// nearer than `OUTLINE_REACH`.
    fn nearest(&self, u: f64, v: f64) -> Option<(f64, u32)> {
        let inside = |c: f64| c >= 0.0 && c < self.side as f64;
        if !inside(u) || !inside(v) {
            return None;
        }
        let bin = &self.bins[v as usize * self.side + u as usize];
        let best = bin
            .iter()
            .map(|&k| (self.distance_to(k, u, v), k))
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        (best.0 <= OUTLINE_REACH).then_some(best)
    }

    /// The distance from a place to the nearest ring, in cells, if it is
    /// nearer than `OUTLINE_REACH`.
    fn near(&self, u: f64, v: f64) -> Option<f64> {
        self.nearest(u, v).map(|n| n.0)
    }

    /// True if a place is inside an odd number of rings.
    fn contains(&self, u: f64, v: f64) -> bool {
        let mut inside = false;
        for l in &self.lines {
            let (ay, by) = (l[1], l[3]);
            if (ay <= v) != (by <= v) {
                let x = l[0] + (v - ay) / (by - ay) * (l[2] - l[0]);
                if x > u {
                    inside = !inside;
                }
            }
        }
        inside
    }

    /// The distance of each cell to the nearest ring and to the sides of the
    /// window, in cells. It is less than zero outside the area.
    fn distances(&self) -> Vec<f64> {
        let side = self.side;
        let count = side * side;
        // The cells inside the area, row by row.
        let mut inside = vec![false; count];
        let mut crossings = Vec::new();
        for y in 0..side {
            let v = y as f64 + 0.5;
            crossings.clear();
            for l in &self.lines {
                let (ay, by) = (l[1], l[3]);
                if (ay <= v) != (by <= v) {
                    crossings.push(l[0] + (v - ay) / (by - ay) * (l[2] - l[0]));
                }
            }
            crossings.sort_by(f64::total_cmp);
            for [a, b] in crossings.as_chunks::<2>().0 {
                let from = (a - 0.5).ceil().max(0.0) as usize;
                let to = ((b - 0.5).ceil().max(0.0) as usize).min(side);
                for x in from..to {
                    inside[y * side + x] = true;
                }
            }
        }
        // The cells near a ring have the exact distance and the nearest
        // line. The other cells take the nearest line of a neighbor.
        let center = |i: usize| ((i % side) as f64 + 0.5, (i / side) as f64 + 0.5);
        let mut distance = vec![f64::INFINITY; count];
        let mut nearest = vec![u32::MAX; count];
        let mut heap = BinaryHeap::new();
        let mut pushes = 0u32;
        let places = par::cells(count, |i| {
            let (u, v) = center(i);
            self.nearest(u, v)
        });
        for (i, place) in places.into_iter().enumerate() {
            if let Some((d, k)) = place {
                distance[i] = d;
                nearest[i] = k;
                heap.push(Low(d, pushes, i));
                pushes += 1;
            }
        }
        while let Some(Low(d, _, i)) = heap.pop() {
            if d > distance[i] {
                continue;
            }
            let (x, y) = (i % side, i / side);
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if nx < 0 || ny < 0 || nx >= side as i64 || ny >= side as i64 {
                    continue;
                }
                let j = ny as usize * side + nx as usize;
                let (u, v) = center(j);
                let dj = self.distance_to(nearest[i], u, v);
                if dj < distance[j] {
                    distance[j] = dj;
                    nearest[j] = nearest[i];
                    heap.push(Low(dj, pushes, j));
                    pushes += 1;
                }
            }
        }
        par::cells(count, |i| {
            let (u, v) = center(i);
            let d = if inside[i] { distance[i] } else { -distance[i] };
            d.min(window_border(side, u, v))
        })
    }

    /// The part of a river inside the area and on `land`, from its first
    /// point there. The line ends where it leaves the area or reaches the
    /// sea.
    fn clip(
        &self,
        line: &StrokeLine,
        window: &Window,
        land: impl Fn(V3) -> bool,
    ) -> Option<StrokeLine> {
        let contains = |p: V3| {
            let inside = window
                .place(p)
                .is_some_and(|(u, v)| self.contains(u, v) && window_border(self.side, u, v) > 0.0);
            inside && land(p)
        };
        let mut river = StrokeLine::new(line.radius(), line.face_size());
        let mut last = None;
        for p in line.points() {
            if contains(p) {
                river.push(p, 1.0);
                last = Some(p);
            } else if let Some(mut a) = last {
                // The place where the line leaves the area.
                let mut b = p;
                for _ in 0..30 {
                    let m = normalize(add(a, b));
                    if contains(m) {
                        a = m;
                    } else {
                        b = m;
                    }
                }
                river.push(a, 1.0);
                break;
            }
        }
        (river.len() >= 2).then_some(river)
    }
}

/// The distance from a place in a window to the sides of the window, less
/// one cell, in cells.
fn window_border(side: usize, u: f64, v: f64) -> f64 {
    let side = side as f64;
    u.min(side - u).min(v).min(side - v) - 1.0
}

/// The distance of each cell of the area to the main river along the cells
/// of the area, in radians. It is infinite for a cell that the main river
/// does not reach.
fn river_distances(window: &Window, chain: &[usize], inside: &[bool], cell: f64) -> Vec<f64> {
    let mut distance = vec![f64::INFINITY; inside.len()];
    let mut queue = FloodQueue::new();
    for &c in chain {
        distance[c] = 0.0;
    }
    for &c in chain {
        // A cell of the start with only such cells around it gives nothing.
        let near = window.neighbors(c);
        if near
            .iter()
            .any(|&j| j != NONE && inside[j as usize] && distance[j as usize] > 0.0)
        {
            queue.push(0.0, c as u32);
        }
    }
    while let Some((d, i)) = queue.pop() {
        let i = i as usize;
        if d > distance[i] {
            continue;
        }
        for (k, &j) in window.neighbors(i).iter().enumerate() {
            if j == NONE || !inside[j as usize] {
                continue;
            }
            let run = if k < 4 { 1.0 } else { SQRT_2 };
            let dj = d + run * cell;
            if dj < distance[j as usize] {
                distance[j as usize] = dj;
                queue.push(dj, j);
            }
        }
    }
    distance
}

/// A field on a square of `side` cells at a place in cells, with bilinear
/// blending between the cell centers.
fn bilinear(field: &[f64], side: usize, u: f64, v: f64) -> f64 {
    let last = side as i64 - 1;
    let (x, y) = (u - 0.5, v - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (tx, ty) = (x - x0, y - y0);
    let at = |dx: i64, dy: i64| {
        let cx = (x0 as i64 + dx).clamp(0, last) as usize;
        let cy = (y0 as i64 + dy).clamp(0, last) as usize;
        field[cy * side + cx]
    };
    let top = at(0, 0) * (1.0 - tx) + at(1, 0) * tx;
    let bottom = at(0, 1) * (1.0 - tx) + at(1, 1) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// The cells that `bilinear` blends at a place.
fn bilinear_cells(side: usize, u: f64, v: f64) -> [usize; 4] {
    let last = side as i64 - 1;
    let (x0, y0) = ((u - 0.5).floor() as i64, (v - 0.5).floor() as i64);
    let at = |dx: i64, dy: i64| {
        let cx = (x0 + dx).clamp(0, last) as usize;
        let cy = (y0 + dy).clamp(0, last) as usize;
        cy * side + cx
    };
    [at(0, 0), at(1, 0), at(0, 1), at(1, 1)]
}

/// A field on a square of `side` cells, blurred by three boxes of `span`
/// cells to each side. Only the cells of `mask` count, and a cell with no
/// such cell near it keeps its value.
fn blur(field: &[f64], mask: &[bool], side: usize, span: usize) -> Vec<f64> {
    // The boxes carry the cells of the mask up to three spans away, so the
    // cells past that keep their values.
    let Some([x0, y0, x1, y1]) = bounds_of(mask, side, 3 * span) else {
        return field.to_vec();
    };
    let (width, height) = (x1 - x0, y1 - y0);
    // The boxes hold the columns of the rectangle as rows, so the sums along
    // the rows come first.
    let at = |k: usize| (y0 + k % height) * side + x0 + k / height;
    let boxes = |value: &(dyn Fn(usize) -> f64 + Sync)| {
        let mut field = par::cells(width * height, |k| value(at(k)));
        for _ in 0..3 {
            let across = box_sums(&field, height, span);
            field = box_sums(&across, width, span);
        }
        field
    };
    let sum = boxes(&|i| if mask[i] { field[i] } else { 0.0 });
    let weight = boxes(&|i| if mask[i] { 1.0 } else { 0.0 });
    let mut out = field.to_vec();
    par::rows(&mut out[y0 * side..y1 * side], side, |y, row| {
        for (x, value) in row[x0..x1].iter_mut().enumerate() {
            let k = x * height + y;
            if weight[k] > 1e-9 {
                *value = sum[k] / weight[k];
            }
        }
    });
    out
}

/// The cells of the rectangle around the cells of `mask`, with `room` cells
/// more at each side.
fn around(mask: &[bool], side: usize, room: usize) -> Vec<bool> {
    let mut out = vec![false; mask.len()];
    if let Some([x0, y0, x1, y1]) = bounds_of(mask, side, room) {
        for y in y0..y1 {
            out[y * side + x0..y * side + x1].fill(true);
        }
    }
    out
}

/// The rectangle of the cells of `mask` on a square of `side` cells, with
/// `room` cells around it: its first cell and its end along x and y.
fn bounds_of(mask: &[bool], side: usize, room: usize) -> Option<[usize; 4]> {
    let (mut x0, mut x1) = (usize::MAX, 0);
    let mut rows = (mask.chunks(side).enumerate()).filter_map(|(y, row)| {
        let first = row.iter().position(|&m| m)?;
        x0 = x0.min(first);
        x1 = x1.max(row.iter().rposition(|&m| m)?);
        Some(y)
    });
    let y0 = rows.next()?;
    let y1 = rows.last().unwrap_or(y0);
    let end = |a: usize| (a + room + 1).min(side);
    Some([
        x0.saturating_sub(room),
        y0.saturating_sub(room),
        end(x1),
        end(y1),
    ])
}

/// The sum of a field over `span` cells to each side along each column of a
/// grid with rows of `width` cells. The columns of the grid are the rows of
/// the result.
fn box_sums(field: &[f64], width: usize, span: usize) -> Vec<f64> {
    /// The columns that go through the grid together.
    const COLUMNS: usize = 16;
    let height = field.len() / width;
    let mut out = vec![0.0; field.len()];
    par::chunks(
        &mut out,
        COLUMNS * height,
        COLUMNS * height,
        |from, part| {
            let first = from / height;
            // The sums of the cells of each column before each row.
            let mut sums = vec![[0.0; COLUMNS]; height + 1];
            for (n, columns) in part.chunks_mut(COLUMNS * height).enumerate() {
                let first = first + n * COLUMNS;
                let count = columns.len() / height;
                for y in 0..height {
                    let row = &field[y * width + first..][..count];
                    let mut next = sums[y];
                    for (sum, value) in next.iter_mut().zip(row) {
                        *sum += value;
                    }
                    sums[y + 1] = next;
                }
                for (x, column) in columns.chunks_mut(height).enumerate() {
                    for (y, out) in column.iter_mut().enumerate() {
                        let (lo, hi) = (y.saturating_sub(span), (y + span + 1).min(height));
                        *out = sums[hi][x] - sums[lo][x];
                    }
                }
            }
        },
    );
    out
}

/// Fills the pits of the changed texels of a rectangle, `width` texels wide.
/// A flood from the texels that did not change, from the border, and from
/// the texels of `sink` takes the texels from the lowest up. A texel of `raise` rises to the level that
/// the flood came from, and with no uplift, not above its old level.
fn fill_texels(
    data: &mut [u16],
    before: &[u16],
    width: usize,
    raise: &(dyn Fn(usize) -> bool + Sync),
    sink: &(dyn Fn(usize) -> bool + Sync),
    uplift: bool,
) {
    let height = data.len() / width.max(1);
    let start: &[u16] = data;
    let mut done = par::cells(data.len(), |k| {
        let (x, y) = (k % width, k / width);
        let border = x == 0 || y == 0 || x + 1 == width || y + 1 == height;
        border || start[k] == before[k] || sink(k)
    });
    let mut queue = LevelQueue::new(data.len());
    // A texel with no open texel next to it gives the flood nothing.
    let open = par::cells(data.len(), |k| {
        let (x, y) = (k % width, k / width);
        let columns = x.saturating_sub(1)..(x + 2).min(width);
        let mut rows = y.saturating_sub(1)..(y + 2).min(height);
        done[k] && rows.any(|v| done[v * width..][columns.clone()].contains(&false))
    });
    for k in (0..data.len()).filter(|&k| open[k]) {
        queue.push(data[k], k);
    }
    while let Some((level, k)) = queue.pop() {
        let (x, y) = ((k % width) as i64, (k / width) as i64);
        for (dx, dy) in crate::flow::STEPS {
            let (u, v) = (x + dx, y + dy);
            if u < 0 || v < 0 || u >= width as i64 || v >= height as i64 {
                continue;
            }
            let j = v as usize * width + u as usize;
            if done[j] {
                continue;
            }
            done[j] = true;
            if data[j] < level && raise(j) {
                let cap = if uplift { u16::MAX } else { before[j] };
                data[j] = level.min(cap).max(data[j]);
            }
            queue.push(data[j], j);
        }
    }
}

/// A queue of texels. The lowest texel comes first, and of two texels at one
/// level, the texel that went in first. A texel goes in one time at most.
struct LevelQueue {
    /// The first and the last texel of each level.
    ends: Vec<(u32, u32)>,
    /// The texel after each texel at the same level.
    after: Vec<u32>,
    /// No texel in the queue is below this level.
    low: usize,
}

impl LevelQueue {
    /// A queue for texels with a number less than `count`.
    fn new(count: usize) -> LevelQueue {
        LevelQueue {
            ends: vec![(NONE, NONE); 1 << 16],
            after: vec![NONE; count],
            low: 1 << 16,
        }
    }

    fn push(&mut self, level: u16, k: usize) {
        let level = usize::from(level);
        let (first, last) = &mut self.ends[level];
        if *first == NONE {
            *first = k as u32;
        } else {
            self.after[*last as usize] = k as u32;
        }
        *last = k as u32;
        self.low = self.low.min(level);
    }

    fn pop(&mut self) -> Option<(u16, usize)> {
        while self.ends.get(self.low)?.0 == NONE {
            self.low += 1;
        }
        let k = self.ends[self.low].0 as usize;
        self.ends[self.low].0 = self.after[k];
        Some((self.low as u16, k))
    }
}

/// Lowers each changed texel of `raise` in a rectangle, `width` texels wide,
/// that is higher than all its 8 neighbors to its highest neighbor, and not
/// below `sea`.
fn cap_texels(
    data: &mut [u16],
    before: &[u16],
    width: usize,
    raise: &(dyn Fn(usize) -> bool + Sync),
    sea: u16,
) {
    let height = data.len() / width.max(1);
    let source = data.to_vec();
    par::rows(data, width, |y, row| {
        if y == 0 || y + 1 >= height {
            return;
        }
        for x in 1..width.saturating_sub(1) {
            let k = y * width + x;
            if source[k] == before[k] || !raise(k) {
                continue;
            }
            let top = (crate::flow::STEPS.iter())
                .map(|&(dx, dy)| {
                    source[(y as i64 + dy) as usize * width + (x as i64 + dx) as usize]
                })
                .max()
                .unwrap_or(u16::MAX);
            row[x] = row[x].min(top.max(sea));
        }
    });
}

/// The rectangle of each face that the cells of an area touch.
fn basin_rects(window: &Window, inside: &[bool], n: usize) -> Vec<(usize, TexelRect)> {
    let side = window.cells;
    let cell = FRAC_PI_2 * window.cell as f64 / n as f64;
    let reach = HALF_DIAGONAL * cell + 2.0 * FRAC_PI_2 / n as f64;
    let mut rects = Vec::new();
    for face in 0..crate::cube::FACES {
        let mut all: Option<TexelRect> = None;
        for i in (0..inside.len()).filter(|&i| inside[i]) {
            let p = window.cell_dir(i % side, i / side);
            if let Some(rect) = brush_rect(n, face, p, reach) {
                all = Some(all.map_or(rect, |r| r.union(rect)));
            }
        }
        if let Some(rect) = all {
            rects.push((face, rect));
        }
    }
    rects
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cube::Elevation;
    use crate::math::{dir_to_lonlat, lonlat_to_dir};

    const N: usize = 256;

    fn level(m: f64) -> u16 {
        Elevation::default().level(m)
    }

    fn spec(density_deg: f64, seed: u32) -> BasinSpec {
        BasinSpec {
            height: f64::from(level(1500.0) - level(0.0)),
            density: density_deg.to_radians(),
            seed,
            erosion: 0.5,
            age: 0.5,
            lakes: 0.0,
            river_cut: 1.0,
            deposition: 0.0,
            branching: 0.0,
            uplift: true,
            particles: None,
            rain: Rain::default(),
            channel: ChannelShape::default(),
            world_km: 6371.0,
            limits: Limits::default(),
        }
    }

    /// The settings of `spec` with particles.
    fn with_particles(density_deg: f64, seed: u32) -> BasinSpec {
        BasinSpec {
            particles: Some(ParticleSettings::default()),
            ..spec(density_deg, seed)
        }
    }

    /// Land at 300 m.
    fn ground() -> Heightmap {
        Heightmap::new(N, level(300.0))
    }

    fn ground_of(n: usize) -> Heightmap {
        Heightmap::new(n, level(300.0))
    }

    /// The half-width of the outline of the tests, in degrees.
    const WIDTH: f64 = 8.0;

    /// The latitude of the middle of the basin at a longitude.
    fn middle(lon: f64, wave: f64) -> f64 {
        wave * (lon.to_radians() * 12.0).sin()
    }

    /// The outline around a line: `WIDTH` degrees to each side of the line
    /// and past the source, with a round end there. The outline ends at the
    /// longitude `to`.
    fn outline_of(from: f64, to: f64, wave: f64) -> Vec<V3> {
        let steps = 200;
        let mut outline = Vec::new();
        for k in 0..=steps {
            let lon = to + (from - to) * k as f64 / steps as f64;
            outline.push(lonlat_to_dir(lon, middle(lon, wave) + WIDTH));
        }
        let center = middle(from, wave);
        for k in 1..50 {
            let a = (90.0 + 180.0 * k as f64 / 50.0).to_radians();
            outline.push(lonlat_to_dir(
                from + WIDTH * a.cos(),
                center + WIDTH * a.sin(),
            ));
        }
        for k in 0..=steps {
            let lon = from + (to - from) * k as f64 / steps as f64;
            outline.push(lonlat_to_dir(lon, middle(lon, wave) - WIDTH));
        }
        outline
    }

    /// True if a place is outside the outline of `outline_of` by `margin`
    /// degrees or more.
    fn outside(lon: f64, lat: f64, from: f64, to: f64, wave: f64, margin: f64) -> bool {
        if lon > to + margin {
            return true;
        }
        if lon < from {
            let center = middle(from, wave);
            return (lon - from).hypot(lat - center) > WIDTH + margin;
        }
        (lat - middle(lon, wave)).abs() > WIDTH + margin
    }

    /// A basin along the equator. The main river goes from `from` to one
    /// degree past `to` degrees of longitude, and it leaves the outline at
    /// `to`.
    fn line(spec: BasinSpec, from: f64, to: f64, wave: f64) -> BasinLine {
        line_of(N, spec, from, to, wave)
    }

    fn line_of(n: usize, spec: BasinSpec, from: f64, to: f64, wave: f64) -> BasinLine {
        let mut line = BasinLine::new(spec, &[outline_of(from, to, wave)], n);
        let steps = 40;
        for k in 0..=steps {
            let lon = from + (to + 1.0 - from) * k as f64 / steps as f64;
            line.push(lonlat_to_dir(lon, middle(lon, wave)));
        }
        line
    }

    fn apply(map: &Heightmap, cut: &BasinCut) -> Heightmap {
        let mut map = map.snapshot();
        map.basin(cut);
        map
    }

    /// The cell angle of a window, in radians.
    fn cell_angle(window: &Window) -> f64 {
        FRAC_PI_2 * window.cell as f64 / window.face_size as f64
    }

    fn touch(side: usize, a: usize, b: usize) -> bool {
        (a % side).abs_diff(b % side) <= 1 && (a / side).abs_diff(b / side) <= 1
    }

    /// Mountains 2,000 m high in the west and lowlands in the east.
    fn mountains_of(n: usize) -> Heightmap {
        let mut map = ground_of(n);
        for y in 0..n {
            for x in 0..n {
                let (lon, _) = dir_to_lonlat(map.texel_dir(0, x, y));
                let range = 2000.0 * smoothstep((-lon - 2.0) / 8.0);
                map.set(0, x, y, level(150.0 + range));
            }
        }
        map
    }

    /// The lakes in a box of longitude and latitude on face 0: the hollows
    /// that a flood from the sides of the box through the 8 neighbors of each
    /// texel fills by `deep` meters or more.
    /// Gives the number of lakes of 4 texels or more, and their texels.
    fn lakes_in(
        map: &Heightmap,
        lon: (f64, f64),
        lat: (f64, f64),
        deep: f64,
        least: usize,
    ) -> (usize, usize) {
        let (_, xa, ya) = map.texel_of(lonlat_to_dir(lon.0, lat.1));
        let (_, xb, yb) = map.texel_of(lonlat_to_dir(lon.1, lat.0));
        let (x0, y0) = (xa.min(xb), ya.min(yb));
        let (w, h) = (xa.max(xb) - x0 + 1, ya.max(yb) - y0 + 1);
        let level = |i: usize| f64::from(map.get(0, (x0 + i % w) as i64, (y0 + i / w) as i64));
        let mut filled: Vec<f64> = (0..w * h).map(level).collect();
        let mut done = vec![false; w * h];
        let mut heap = BinaryHeap::new();
        let mut pushes = 0u32;
        for i in 0..w * h {
            let (x, y) = (i % w, i / w);
            if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                done[i] = true;
                heap.push(Low(filled[i], pushes, i));
                pushes += 1;
            }
        }
        while let Some(Low(l, _, i)) = heap.pop() {
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            for (dx, dy) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ] {
                let (u, v) = (x + dx, y + dy);
                if u < 0 || v < 0 || u >= w as i64 || v >= h as i64 {
                    continue;
                }
                let j = v as usize * w + u as usize;
                if !done[j] {
                    done[j] = true;
                    filled[j] = filled[j].max(l);
                    heap.push(Low(filled[j], pushes, j));
                    pushes += 1;
                }
            }
        }
        let wet: Vec<bool> = (0..w * h)
            .map(|i| (filled[i] - level(i)) * Elevation::default().meters_per_level() >= deep)
            .collect();
        let mut seen = vec![false; w * h];
        let (mut lakes, mut texels) = (0, 0);
        for start in (0..w * h).filter(|&i| wet[i]) {
            if seen[start] {
                continue;
            }
            let (mut size, mut todo) = (0, vec![start]);
            seen[start] = true;
            while let Some(i) = todo.pop() {
                size += 1;
                let (x, y) = ((i % w) as i64, (i / w) as i64);
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (u, v) = (x + dx, y + dy);
                    if u < 0 || v < 0 || u >= w as i64 || v >= h as i64 {
                        continue;
                    }
                    let j = v as usize * w + u as usize;
                    if wet[j] && !seen[j] {
                        seen[j] = true;
                        todo.push(j);
                    }
                }
            }
            if size >= least {
                lakes += 1;
                texels += size;
            }
        }
        (lakes, texels)
    }

    #[test]
    fn the_lakes_setting_puts_lakes_on_the_streams() {
        let n = 2048;
        let ground = ground_of(n);
        let lakes = |amount: f64| {
            let spec = BasinSpec {
                lakes: amount,
                ..spec(2.0, 7)
            };
            let line = line_of(n, spec, -20.0, 20.0, 2.0);
            let map = apply(&ground, &basin(&ground, &line));
            // A lake shows if it covers 20 texels or more.
            lakes_in(&map, (-22.0, 22.0), (-12.0, 12.0), 1.0, 20)
        };
        let (none, some) = (lakes(0.0), lakes(1.0));
        assert!(some.0 >= none.0 + 5, "{none:?}, {some:?}");
    }

    #[test]
    fn a_stream_with_no_valley_gets_no_dam() {
        // A plain that falls gently to the east.
        let side = 64;
        let make = |valley: bool| {
            let window = Window {
                face: 0,
                x0: 0,
                y0: 0,
                cell: 1,
                cells: side,
                face_size: 4096,
            };
            let count = side * side;
            let levels: Vec<f64> = (0..count)
                .map(|i| {
                    let (x, y) = (i % side, i / side);
                    let sides = if valley { 100.0 } else { 0.0 };
                    1000.0 - x as f64 + sides * y.abs_diff(32) as f64
                })
                .collect();
            Level {
                window,
                inside: vec![true; count],
                chains: Vec::new(),
                ends: Vec::new(),
                outlets: (0..side).map(|y| y * side + side - 1).collect(),
                near: vec![0; count],
                distance: vec![PI; count],
                along: vec![0.0; count],
                edge: vec![1.0; count],
                side_edge: vec![1.0; count],
                rain: vec![1.0; count],
                old: levels.clone(),
                levels,
                relief: vec![1000.0; count],
                gully: 0.0,
                lifts: Vec::new(),
                frozen: Vec::new(),
                bed: vec![0.0; count],
                sea: 0.0,
                seed: 7,
                branching: 0.0,
                noise: Vec::new(),
                first: None,
            }
        };
        let dams = |valley: bool| {
            let mut level = make(valley);
            let before = level.levels.clone();
            let routing = level.route_with(20.0);
            level.lakes(&routing, 4, 20.0 * FRAC_PI_2 / 4096.0, 20.0, 7);
            level.levels != before
        };
        assert!(dams(true));
        assert!(!dams(false));
    }

    #[test]
    fn each_cell_next_to_the_sea_is_an_outlet() {
        // Land rises from a straight coast. The cells next to the sea are not
        // inside, so the outlets are the inside cells next to them.
        let side = 32;
        let window = Window {
            face: 0,
            x0: 0,
            y0: 0,
            cell: 1,
            cells: side,
            face_size: 4096,
        };
        let count = side * side;
        let cell = FRAC_PI_2 / 4096.0;
        let sea = 1000.0;
        let old: Vec<f64> = (0..count)
            .map(|i| {
                let y = i / side;
                if y < 8 {
                    900.0
                } else {
                    1000.0 + 10.0 * y as f64
                }
            })
            .collect();
        let sea_cells: Vec<usize> = (0..count).filter(|&i| old[i] < sea).collect();
        let to_sea = river_distances(&window, &sea_cells, &vec![true; count], cell);
        let edge: Vec<f64> = (0..count)
            .map(|i| {
                let (x, y) = (i % side, i / side);
                let border = x.min(y).min(side - 1 - x).min(side - 1 - y) as f64 + 0.5;
                (border * cell).min(to_sea[i] - 0.5 * cell)
            })
            .collect();
        let AreaSide {
            inside,
            coast: outlets,
            ..
        } = AreaSide::new(&window, &edge, &[], &old, sea);
        let wet = |j: usize| {
            old[j] < sea
                || (window.neighbors(j).iter()).any(|&k| k != NONE && old[k as usize] < sea)
        };
        let coast: Vec<usize> = (0..count)
            .filter(|&i| inside[i])
            .filter(|&i| {
                (window.neighbors(i).iter())
                    .any(|&j| j != NONE && !inside[j as usize] && wet(j as usize))
            })
            .collect();
        assert!(coast.len() >= side / 2, "{} coast cells", coast.len());
        for c in coast {
            assert!(outlets.contains(&c), "cell {c} is not an outlet");
        }
    }

    #[test]
    fn all_the_water_of_the_basin_leaves_at_the_outlet() {
        for (n, seed) in [(N, 7), (2048, 7), (2048, 20)] {
            let line = line_of(n, spec(2.0, seed), -20.0, 20.0, 2.0);
            let net = basin(&ground_of(n), &line).net.unwrap();
            let outlet = *net.chains[0].last().unwrap();
            // Each cell of the area drains to the outlet.
            for i in (0..net.inside.len()).filter(|&i| net.inside[i]) {
                let mut at = i;
                while net.receiver[at] != OUT {
                    let to = net.receiver[at] as usize;
                    assert!(net.inside[to], "cell {at} drains out of the basin");
                    at = to;
                }
                assert_eq!(at, outlet, "face size {n}, cell {i}");
            }
            if n > N {
                assert!(net.window.cell > 1, "{:?}", net.window);
            }
        }
    }

    /// The outlet that each cell of the area drains to.
    fn drains_to(net: &BasinNet) -> Vec<usize> {
        (0..net.inside.len())
            .filter(|&i| net.inside[i])
            .map(|i| {
                let mut at = i;
                while net.receiver[at] != OUT {
                    let to = net.receiver[at] as usize;
                    assert!(net.inside[to], "cell {at} drains out of the basin");
                    at = to;
                }
                at
            })
            .collect()
    }

    #[test]
    fn an_outline_with_no_river_makes_a_network_with_no_fixed_river() {
        for seed in [7, 20] {
            let line = BasinLine::new(spec(2.0, seed), &[outline_of(-20.0, 20.0, 2.0)], N);
            assert!(!line.has_river());
            let cut = basin(&ground(), &line);
            assert!(!cut.rects.is_empty());
            let net = cut.net.unwrap();
            assert!(net.rivers.is_empty());
            assert!(net.chains.is_empty());
            // The area is long, so the streams leave it at more than one
            // outlet.
            assert!(net.outlets.len() > 1, "seed {seed}");
            for outlet in drains_to(&net) {
                assert!(net.outlets.contains(&outlet), "seed {seed}");
            }
        }
    }

    #[test]
    fn the_network_is_the_same_for_equal_input() {
        let line = BasinLine::new(spec(2.0, 7), &[outline_of(-20.0, 20.0, 2.0)], N);
        let map = mountains_of(N);
        let a = basin(&map, &line);
        let b = basin(&map.snapshot(), &line.clone());
        assert!(a.rects == b.rects);
        // Another seed gives another network on flat ground.
        let flat = |seed| basin(&ground(), &line.with_spec(spec(2.0, seed)));
        assert!(flat(7).rects != flat(8).rects);
    }

    #[test]
    fn branching_and_deposition_change_an_area_with_no_river() {
        let ring = outline_of(-20.0, 20.0, 2.0);
        let make = |deposition: f64, branching: f64| {
            let spec = BasinSpec {
                deposition,
                branching,
                ..spec(2.0, 7)
            };
            basin(
                &hills(),
                &BasinLine::new(spec, std::slice::from_ref(&ring), N),
            )
            .rects
        };
        let plain = make(0.0, 0.0);
        assert!(make(0.8, 0.0) != plain);
        assert!(make(0.0, 0.8) != plain);
    }

    #[test]
    fn the_main_river_follows_the_drawn_line() {
        for (n, wave) in [(N, 0.0), (N, 3.0), (2048, 3.0)] {
            let line = line_of(n, spec(2.0, 7), -20.0, 20.0, wave);
            let net = basin(&ground_of(n), &line).net.unwrap();
            let side = net.window.cells;
            let cell = cell_angle(&net.window);
            for (k, &c) in net.chains[0].iter().enumerate() {
                let (d, _) = net.rivers[0].nearest(net.window.cell_dir(c % side, c / side));
                assert!(
                    d <= cell,
                    "face size {n}, wave {wave}: cell {k} is {} cells off",
                    d / cell
                );
            }
            // The main river runs from the source to the outline.
            let ends = [line.points()[0], lonlat_to_dir(20.0, middle(20.0, wave))];
            let first = net.chains[0][0];
            let last = *net.chains[0].last().unwrap();
            let dir = |c: usize| net.window.cell_dir(c % side, c / side);
            assert!(angle(dir(first), ends[0]) <= cell);
            assert!(angle(dir(last), ends[1]) <= cell);
        }
    }

    #[test]
    fn a_density_above_the_half_width_changes_the_basin() {
        // The half-width of the outline is less than 8 degrees.
        let ground = ground();
        let levels = |degrees: f64| {
            let line = line(spec(degrees, 7), -25.0, 25.0, 0.0);
            let map = apply(&ground, &basin(&ground, &line));
            (0..=200)
                .map(|k| {
                    let lon = -20.0 + 40.0 * f64::from(k) / 200.0;
                    f64::from(map.sample(lonlat_to_dir(lon, 4.0)))
                })
                .collect::<Vec<f64>>()
        };
        let (wide, wider) = (levels(10.0), levels(25.0));
        let change = wide
            .iter()
            .zip(&wider)
            .map(|(a, b)| (a - b).abs())
            .sum::<f64>();
        assert!(change > 0.0, "the basin does not change");
    }

    #[test]
    fn the_main_river_is_not_above_the_old_ground() {
        // Hills, and a ridge across the basin.
        let mut map = ground();
        for face in 0..crate::cube::FACES {
            for y in 0..N {
                for x in 0..N {
                    let p = map.texel_dir(face, x, y);
                    let (lon, lat) = dir_to_lonlat(p);
                    let hills = 400.0 * fractal(p, 0.08, 3);
                    let ridge = 900.0 * (-((lon + 0.6 * lat - 2.0) / 2.5).powi(2)).exp();
                    map.set(face, x, y, level(500.0 + hills + ridge));
                }
            }
        }
        let line = line(spec(2.0, 7), -20.0, 20.0, 2.0);
        let cut = basin(&map, &line);
        let after = apply(&map, &cut);
        let net = cut.net.unwrap();
        let side = net.window.cells;
        // The bed of the channel is at or below the lowest old ground near
        // it and upstream of it, with a margin for the depth of the channel.
        let margin = DEPTH_M / Elevation::default().meters_per_level();
        let mut low = f64::MAX;
        for &c in &net.chains[0] {
            let (face, x, y) = after.texel_of(net.window.cell_dir(c % side, c / side));
            let near = |a: usize| a.saturating_sub(1)..=(a + 1).min(N - 1);
            let texels = || near(y).flat_map(|y| near(x).map(move |x| (x, y)));
            let lowest = |map: &Heightmap| {
                texels()
                    .map(|(x, y)| f64::from(map.get(face, x as i64, y as i64)))
                    .fold(f64::MAX, f64::min)
            };
            low = low.min(lowest(&map));
            let bed = lowest(&after);
            // At the outline, the change goes to zero, so the bed meets the
            // old ground there.
            let (lon, _) = dir_to_lonlat(net.window.cell_dir(c % side, c / side));
            if lon < 19.0 {
                assert!(
                    bed <= low + margin,
                    "the bed is {bed}, the old ground {low}"
                );
            }
        }
    }

    /// Low land from 2 m to 38 m, with the sea east of longitude 12, at
    /// -200 m.
    fn coast() -> Heightmap {
        let mut map = Heightmap::new(N, level(10.0));
        for face in 0..crate::cube::FACES {
            for y in 0..N {
                for x in 0..N {
                    let p = map.texel_dir(face, x, y);
                    let (lon, _) = dir_to_lonlat(p);
                    let m = if lon > 12.0 && lon < 60.0 {
                        -200.0
                    } else {
                        20.0 + 18.0 * fractal(p, 0.05, 3).clamp(-1.0, 1.0)
                    };
                    map.set(face, x, y, level(m));
                }
            }
        }
        map
    }

    #[test]
    fn the_sea_in_the_outline_does_not_change_and_the_land_stays_above_it() {
        let map = coast();
        let sea = level(0.0);
        let line = line(spec(2.0, 7), -20.0, 20.0, 2.0);
        let cut = basin(&map, &line);
        let (mut lower, mut at_sea, mut land) = (0, 0, 0);
        for (face, rect, data) in &cut.rects {
            let width = rect.x1 - rect.x0;
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let new = data[(y - rect.y0) * width + x - rect.x0];
                    let old = map.get(*face, x as i64, y as i64);
                    if old < sea {
                        assert_eq!(new, old, "face {face}, texel {x}, {y}");
                        continue;
                    }
                    assert!(new >= sea, "face {face}, texel {x}, {y}");
                    land += 1;
                    lower += usize::from(new < old);
                    at_sea += usize::from(new <= sea + 1);
                }
            }
        }
        // The basin erodes the land, but the lowlands do not go flat at sea
        // level.
        assert!(lower > land / 100, "{lower} of {land} texels are lower");
        assert!(
            at_sea < land / 100,
            "{at_sea} of {land} texels are at sea level"
        );
        // The main river ends at the coast.
        let net = cut.net.unwrap();
        let side = net.window.cells;
        let &outlet = net.chains[0].last().unwrap();
        let (lon, _) = dir_to_lonlat(net.window.cell_dir(outlet % side, outlet / side));
        assert!((lon - 12.0).abs() < 1.0, "the outlet is at {lon}");
    }

    #[test]
    fn the_coast_takes_water_for_each_seed() {
        let map = coast();
        // An outline across the coast, with no drawn river.
        let ring: Vec<V3> = (0..120)
            .map(|k| {
                let a = k as f64 / 120.0 * std::f64::consts::TAU;
                lonlat_to_dir(10.0 + 4.0 * a.cos(), 2.4 * a.sin())
            })
            .collect();
        for seed in 0..12 {
            let line = BasinLine::new(spec(4.0, seed), std::slice::from_ref(&ring), N);
            let net = basin(&map, &line).net.unwrap();
            let side = net.window.cells;
            let at_coast = |o: usize| {
                let (lon, _) = dir_to_lonlat(net.window.cell_dir(o % side, o / side));
                (lon - 12.0).abs() < 1.0
            };
            assert!(
                drains_to(&net).into_iter().any(at_coast),
                "seed {seed}: no water reaches the sea"
            );
        }
    }

    /// Writes pictures of basins of six seeds on low land at a coast to
    /// `target/outlet-<tag>-<seed>.ppm`, with no drawn river. `TAG` sets the
    /// tag.
    #[test]
    #[ignore = "manual"]
    fn manual_sea_outlet_pictures() {
        let n = 512;
        let mut map = Heightmap::new(n, level(10.0));
        for face in 0..crate::cube::FACES {
            for y in 0..n {
                for x in 0..n {
                    let p = map.texel_dir(face, x, y);
                    let (lon, _) = dir_to_lonlat(p);
                    let coast = 12.0 + 0.8 * fractal(p, 0.1, 9);
                    let m = if lon > coast && lon < 60.0 {
                        -200.0
                    } else {
                        20.0 + 18.0 * fractal(p, 0.05, 3).clamp(-1.0, 1.0)
                    };
                    map.set(face, x, y, level(m));
                }
            }
        }
        let ring: Vec<V3> = (0..120)
            .map(|k| {
                let a = k as f64 / 120.0 * std::f64::consts::TAU;
                lonlat_to_dir(10.0 + 4.0 * a.cos(), 2.4 * a.sin())
            })
            .collect();
        let tag = std::env::var("TAG").unwrap_or_else(|_| "after".to_string());
        for seed in 0..6u32 {
            let mut spec = spec(2.0, seed);
            spec.height = f64::from(level(300.0) - level(0.0));
            let line = BasinLine::new(spec, std::slice::from_ref(&ring), n);
            let after = apply(&map, &basin(&map, &line));
            let (w, h) = (480usize, 320usize);
            let mut img = vec![0u8; w * h * 3];
            for y in 0..h {
                for x in 0..w {
                    let lon = 4.0 + 12.0 * x as f64 / w as f64;
                    let lat = 4.0 - 8.0 * y as f64 / h as f64;
                    let p = lonlat_to_dir(lon, lat);
                    let m = (f64::from(after.sample(p)) - f64::from(level(0.0)))
                        * Elevation::default().meters_per_level();
                    let px = &mut img[(y * w + x) * 3..][..3];
                    if m < 0.0 {
                        px.copy_from_slice(&[70, 100, 170]);
                    } else {
                        let t = (m / 300.0).clamp(0.0, 1.0);
                        let c = |a: f64, b: f64| (a + (b - a) * t) as u8;
                        px.copy_from_slice(&[c(40.0, 235.0), c(90.0, 220.0), c(60.0, 170.0)]);
                    }
                    let (dl, dt) = (lon - 10.0, lat / 0.6);
                    if ((dl * dl + dt * dt).sqrt() - 4.0).abs() < 0.03 {
                        px.copy_from_slice(&[255, 255, 255]);
                    }
                }
            }
            let mut out = format!("P6 {w} {h} 255\n").into_bytes();
            out.extend(img);
            std::fs::write(format!("../../target/outlet-{tag}-{seed}.ppm"), out).unwrap();
        }
    }

    #[test]
    fn the_basin_follows_the_outline() {
        // The outline goes 12 degrees to the north of the main river and 5
        // degrees to the south.
        let mut outline = Vec::new();
        for k in 0..=100 {
            outline.push(lonlat_to_dir(20.0 - 40.0 * f64::from(k) / 100.0, 12.0));
        }
        for k in 0..=100 {
            outline.push(lonlat_to_dir(-20.0 + 40.0 * f64::from(k) / 100.0, -5.0));
        }
        let mut line = BasinLine::new(spec(2.0, 7), &[outline], N);
        for k in 0..=40 {
            line.push(lonlat_to_dir(-15.0 + 36.0 * f64::from(k) / 40.0, 0.0));
        }
        let map = ground();
        let cut = basin(&map, &line);
        let (mut north, mut south) = (f64::MIN, f64::MAX);
        for (face, rect, data) in &cut.rects {
            let width = rect.x1 - rect.x0;
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    if data[(y - rect.y0) * width + x - rect.x0]
                        != map.get(*face, x as i64, y as i64)
                    {
                        let (_, lat) = dir_to_lonlat(map.texel_dir(*face, x, y));
                        north = north.max(lat);
                        south = south.min(lat);
                    }
                }
            }
        }
        assert!(
            north > 10.0 && north < 12.1,
            "the basin ends at {north} north"
        );
        assert!(
            south < -3.0 && south > -5.1,
            "the basin ends at {south} south"
        );
    }

    /// Hills with a ridge across the basin.
    fn hills() -> Heightmap {
        hills_of(N)
    }

    fn hills_of(n: usize) -> Heightmap {
        let mut map = ground_of(n);
        for face in 0..crate::cube::FACES {
            for y in 0..n {
                for x in 0..n {
                    let p = map.texel_dir(face, x, y);
                    let (lon, lat) = dir_to_lonlat(p);
                    let hills = 400.0 * fractal(p, 0.08, 3);
                    let ridge = 900.0 * (-((lon + 0.6 * lat - 2.0) / 2.5).powi(2)).exp();
                    map.set(face, x, y, level(500.0 + hills + ridge));
                }
            }
        }
        map
    }

    #[test]
    fn equal_input_gives_equal_texels() {
        let map = hills();
        for uplift in [true, false] {
            for seed in [7, 8] {
                let spec = BasinSpec {
                    uplift,
                    ..spec(2.0, seed)
                };
                let line = line(spec, -20.0, 20.0, 2.0);
                assert!(basin(&map, &line).rects == basin(&map, &line).rects);
            }
        }
    }

    /// A hash of the texels of a cut.
    fn texel_hash(cut: &BasinCut) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut add = |v: u64| hash = (hash ^ v).wrapping_mul(0x100_0000_01b3);
        for (face, rect, texels) in &cut.rects {
            for v in [*face, rect.x0, rect.y0, rect.x1, rect.y1] {
                add(v as u64);
            }
            texels.iter().for_each(|&t| add(u64::from(t)));
        }
        hash
    }

    /// The texels of fixed basins are those of a known run, bit for bit.
    #[test]
    fn the_texels_of_a_basin_are_unchanged() {
        let map = hills();
        let cases = [
            (true, 0.0, 0.0, 7),
            (true, 0.5, 0.0, 7),
            (false, 0.5, 0.0, 8),
            (true, 0.0, 0.6, 9),
        ];
        let mut hashes = Vec::new();
        for (uplift, deposition, lakes, seed) in cases {
            let spec = BasinSpec {
                uplift,
                deposition,
                lakes,
                ..spec(2.0, seed)
            };
            let line = line(spec, -20.0, 20.0, 2.0);
            hashes.push(texel_hash(&basin(&map, &line)));
        }
        let want = [
            0xe842_b487_0d3a_4046,
            0x03f4_9684_cf15_3ab0,
            0x1dfe_22fb_5f79_5312,
            0x2d12_1a95_ab17_09bc,
        ];
        assert_eq!(hashes, want);
    }

    #[test]
    fn each_cell_drains_to_an_outlet() {
        let line = rivers_of(N, spec(2.0, 7), &[TRUNK, TRIBUTARY]);
        let net = basin(&hills(), &line).net.unwrap();
        let mut outlets: Vec<usize> = (net.chains.iter().zip(&net.ends))
            .filter(|&(chain, &end)| end == OUT && !chain.is_empty())
            .map(|(chain, _)| *chain.last().unwrap())
            .collect();
        outlets.extend(&net.outlets);
        for i in (0..net.inside.len()).filter(|&i| net.inside[i]) {
            let (mut at, mut steps) = (i, 0);
            while net.receiver[at] != OUT {
                let to = net.receiver[at];
                assert!(to != NONE && net.inside[to as usize], "cell {at}");
                at = to as usize;
                steps += 1;
                assert!(steps <= net.inside.len(), "the path of cell {i} ends");
            }
            assert!(outlets.contains(&at), "cell {i} ends at {at}");
        }
    }

    #[test]
    fn no_changed_texel_is_a_knob() {
        let map = hills();
        let mpl = map.elevation().meters_per_level();
        for (seed, deposition) in [(7, 0.0), (8, 0.0), (7, 1.0)] {
            let spec = BasinSpec {
                deposition,
                ..spec(2.0, seed)
            };
            let cut = basin(&map, &line(spec, -20.0, 20.0, 2.0));
            let after = apply(&map, &cut);
            let mut changed = 0;
            for (face, rect, data) in &cut.rects {
                let width = rect.x1 - rect.x0;
                for (k, &new) in data.iter().enumerate() {
                    let (x, y) = ((rect.x0 + k % width) as i64, (rect.y0 + k / width) as i64);
                    if new == map.get(*face, x, y) {
                        continue;
                    }
                    changed += 1;
                    let top = (crate::flow::STEPS.iter())
                        .map(|&(dx, dy)| after.get(*face, x + dx, y + dy))
                        .max()
                        .unwrap();
                    let above = (f64::from(new) - f64::from(top)) * mpl;
                    assert!(
                        above <= 0.5,
                        "the texel {x}, {y} is {above} m above its neighbors"
                    );
                }
            }
            assert!(changed > 1000);
        }
    }

    #[test]
    fn deposition_raises_the_main_river_and_it_still_falls() {
        let map = hills();
        let net = |deposition: f64| {
            let spec = BasinSpec {
                deposition,
                ..spec(2.0, 7)
            };
            basin(&map, &line(spec, -20.0, 20.0, 2.0)).net.unwrap()
        };
        let (plain, filled) = (net(0.0), net(1.0));
        let main = &filled.chains[0];
        assert_eq!(main, &plain.chains[0]);
        assert!(main.iter().any(|&c| filled.levels[c] > plain.levels[c]));
        for pair in main.windows(2) {
            assert!(filled.levels[pair[1]] <= filled.levels[pair[0]]);
        }
    }

    #[test]
    fn the_main_river_falls_with_particles() {
        let map = hills();
        let cut = basin(&map, &line(with_particles(2.0, 7), -20.0, 20.0, 2.0));
        let net = cut.net.unwrap();
        for pair in net.chains[0].windows(2) {
            assert!(net.levels[pair[1]] <= net.levels[pair[0]]);
        }
    }

    #[test]
    fn a_basin_with_particles_is_equal_for_equal_input_and_stays_in_the_outline() {
        let map = hills();
        let line = line(with_particles(2.0, 7), -20.0, 20.0, 2.0);
        let cut = basin(&map, &line);
        assert!(!cut.rects.is_empty());
        assert!(cut.rects == basin(&map, &line).rects);
        for (face, rect, data) in &cut.rects {
            let width = rect.x1 - rect.x0;
            for (k, &new) in data.iter().enumerate() {
                let (x, y) = (rect.x0 + k % width, rect.y0 + k / width);
                let (lon, lat) = dir_to_lonlat(map.texel_dir(*face, x, y));
                if outside(lon, lat, -20.0, 20.0, 2.0, 1.0) {
                    assert_eq!(new, map.get(*face, x as i64, y as i64), "{lon}, {lat}");
                }
            }
        }
    }

    #[test]
    fn a_basin_with_particles_and_no_uplift_raises_no_texel() {
        let map = hills();
        let spec = BasinSpec {
            uplift: false,
            ..with_particles(2.0, 7)
        };
        let cut = basin(&map, &line(spec, -20.0, 20.0, 2.0));
        assert!(!cut.rects.is_empty());
        for (face, rect, data) in &cut.rects {
            let width = rect.x1 - rect.x0;
            for (k, &new) in data.iter().enumerate() {
                let (x, y) = (rect.x0 + k % width, rect.y0 + k / width);
                assert!(new <= map.get(*face, x as i64, y as i64));
            }
        }
    }

    #[test]
    fn a_basin_with_particles_stops() {
        let line = line(with_particles(2.0, 7), -20.0, 20.0, 2.0);
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let stop = || calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 8;
        assert!(basin_until(&hills(), &line, None, &stop).is_none());
    }

    #[test]
    fn the_settings_of_the_stream_power_have_no_effect_on_a_basin_with_particles() {
        let map = hills();
        let spec = with_particles(2.0, 7);
        let other = BasinSpec {
            erosion: 1.0,
            deposition: 1.0,
            branching: 1.0,
            rain: Rain {
                wind: 270.0,
                shadow: 1.0,
            },
            ..spec
        };
        let run = |spec| basin(&map, &line(spec, -20.0, 20.0, 2.0)).rects;
        assert!(run(spec) == run(other));
    }

    #[test]
    fn with_no_uplift_no_texel_rises() {
        let map = hills();
        for deposition in [0.0, 1.0] {
            let spec = BasinSpec {
                uplift: false,
                deposition,
                ..spec(2.0, 7)
            };
            let cut = basin(&map, &line(spec, -20.0, 20.0, 2.0));
            assert!(!cut.rects.is_empty());
            let mut lower = 0;
            for (face, rect, data) in &cut.rects {
                let width = rect.x1 - rect.x0;
                for (k, &new) in data.iter().enumerate() {
                    let (x, y) = (rect.x0 + k % width, rect.y0 + k / width);
                    let old = map.get(*face, x as i64, y as i64);
                    assert!(new <= old, "the texel {x}, {y} rises from {old} to {new}");
                    lower += usize::from(new < old);
                }
            }
            assert!(lower > 0);
        }
    }

    #[test]
    fn equal_branchings_give_equal_texels_and_branching_changes_them() {
        let map = hills();
        let cut = |branching: f64| {
            let spec = BasinSpec {
                branching,
                ..spec(2.0, 7)
            };
            texel_hash(&basin(&map, &line(spec, -20.0, 20.0, 2.0)))
        };
        let half = cut(0.5);
        assert_eq!(half, cut(0.5));
        assert_ne!(half, cut(0.0));
    }

    #[test]
    fn the_branching_setting_is_from_0_to_1() {
        for (set, want) in [(-1.0, 0.0), (0.4, 0.4), (2.0, 1.0), (f64::NAN, 0.0)] {
            let spec = BasinSpec {
                branching: set,
                ..spec(2.0, 7)
            };
            let line = BasinLine::new(spec, &[], 512);
            assert_eq!(line.spec().branching, want);
        }
    }

    #[test]
    fn the_deposition_setting_is_from_0_to_1() {
        for (set, want) in [(-1.0, 0.0), (0.4, 0.4), (2.0, 1.0)] {
            let spec = BasinSpec {
                deposition: set,
                ..spec(2.0, 7)
            };
            let line = BasinLine::new(spec, &[], 512);
            assert_eq!(line.spec().deposition, want);
        }
    }

    #[test]
    fn with_no_river_cut_the_rivers_follow_the_lowest_old_ground() {
        let map = hills();
        let spec = BasinSpec {
            river_cut: 0.0,
            ..spec(2.0, 7)
        };
        let net = basin(&map, &line(spec, -20.0, 20.0, 2.0)).net.unwrap();
        let old: Vec<f64> = WindowHeights::new(&map, net.window)
            .levels
            .iter()
            .map(|&l| f64::from(l))
            .collect();
        let depth =
            (DEPTH_M / Elevation::default().meters_per_level()).min(DEPTH_SHARE * spec.height);
        for chain in &net.chains {
            let mut low = f64::MAX;
            for &c in chain {
                let near = net.window.neighbors(c);
                let around = near.iter().filter(|&&j| j != NONE);
                low = low.min(around.fold(old[c], |m, &j| m.min(old[j as usize])));
                let level = net.levels[c];
                assert!(level <= old[c] + depth + 1.0, "{level} over {}", old[c]);
                assert!(level >= low - depth - 1.0, "{level} under {low}");
            }
        }
    }

    #[test]
    fn erosion_age_and_height_change_the_texels() {
        // The Erosion setting changes the finer levels, so the map has them.
        let n = 2048;
        let map = hills_of(n);
        let base = spec(2.0, 7);
        let rects = |spec: BasinSpec| basin(&map, &line_of(n, spec, -20.0, 20.0, 2.0)).rects;
        let before = rects(base);
        let changed = [
            BasinSpec {
                erosion: 1.0,
                ..base
            },
            BasinSpec { age: 0.0, ..base },
            BasinSpec {
                height: 0.5 * base.height,
                ..base
            },
        ];
        for spec in changed {
            assert!(rects(spec) != before, "{spec:?}");
        }
    }

    #[test]
    fn a_basin_stops_at_each_level() {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

        let map = ground();
        let line = line(spec(2.0, 7), -20.0, 20.0, 2.0);
        let calls = AtomicUsize::new(0);
        basin_until(&map, &line, None, &|| {
            calls.fetch_add(1, Relaxed);
            false
        })
        .unwrap();
        let calls = calls.into_inner();
        for last in (0..calls).step_by(calls.div_ceil(24)) {
            let count = AtomicUsize::new(0);
            let stop = || count.fetch_add(1, Relaxed) >= last;
            assert!(
                basin_until(&map, &line, None, &stop).is_none(),
                "call {last}"
            );
        }
    }

    #[test]
    fn another_seed_gives_another_network() {
        let map = ground();
        let cut = |seed: u32| basin(&map, &line(spec(2.0, seed), -20.0, 20.0, 0.0));
        let (a, b, c) = (cut(7), cut(7), cut(8));
        assert!(a.rects == b.rects);
        let (a, c) = (a.net.unwrap(), c.net.unwrap());
        let inside = (0..a.inside.len()).filter(|&i| a.inside[i] && c.inside[i]);
        let (all, other) = inside.fold((0, 0), |(all, other), i| {
            (all + 1, other + usize::from(a.receiver[i] != c.receiver[i]))
        });
        assert!(10 * other > all, "{other} of {all} cells");
    }

    #[test]
    fn the_ground_outside_the_basin_does_not_change() {
        for ceiling in [None, Some(level(800.0))] {
            let map = ground();
            let mut spec = spec(2.0, 7);
            if let Some(ceiling) = ceiling {
                spec.limits.ceiling = ceiling;
            }
            let line = line(spec, -20.0, 20.0, 2.0);
            let cut = basin(&map, &line);
            let mut changed = 0;
            for (face, rect, data) in &cut.rects {
                let width = rect.x1 - rect.x0;
                for y in rect.y0..rect.y1 {
                    for x in rect.x0..rect.x1 {
                        let new = data[(y - rect.y0) * width + x - rect.x0];
                        let old = map.get(*face, x as i64, y as i64);
                        let (lon, lat) = dir_to_lonlat(map.texel_dir(*face, x, y));
                        if outside(lon, lat, -20.0, 20.0, 2.0, 0.1) {
                            assert_eq!(new, old, "face {face}, texel {x}, {y}");
                        }
                        if let Some(ceiling) = ceiling {
                            assert!(new <= ceiling, "face {face}, texel {x}, {y}");
                        }
                        changed += usize::from(new != old);
                    }
                }
            }
            assert!(changed > 1000, "{changed} texels changed");
        }
    }

    #[test]
    fn a_basin_across_a_face_edge_has_no_seam() {
        let map = ground();
        // Face 0 and face 2 meet at longitude 45.
        let line = line(spec(2.0, 7), 30.0, 60.0, 0.0);
        let cut = basin(&map, &line);
        let faces: Vec<usize> = cut.rects.iter().map(|r| r.0).collect();
        assert!(faces.contains(&0) && faces.contains(&2), "{faces:?}");
        let after = apply(&map, &cut);
        // A channel near the edge gives large jumps in a few rows, so the
        // test takes the median jump over the rows of the basin. The +u edge
        // of face 0 meets the -v edge of face 2.
        let level =
            |face: usize, x: usize, y: usize| i64::from(after.get(face, x as i64, y as i64));
        let (mut edge, mut inside) = (Vec::new(), Vec::new());
        for m in 104..=152 {
            let near = (N - 8..N).map(|x| level(0, x, m));
            let row: Vec<i64> = near.chain((0..8).map(|i| level(2, m, N - 1 - i))).collect();
            for (k, pair) in row.windows(2).enumerate() {
                let jump = (pair[1] - pair[0]).abs();
                if k == 7 {
                    edge.push(jump)
                } else {
                    inside.push(jump)
                }
            }
        }
        let median = |mut jumps: Vec<i64>| {
            jumps.sort_unstable();
            jumps[jumps.len() / 2]
        };
        let (edge, inside) = (median(edge), median(inside));
        assert!(
            edge <= 2 * inside + 4,
            "the median jump at the edge is {edge}, and inside it is {inside}"
        );
    }

    #[test]
    fn the_cells_of_the_line_are_a_chain() {
        let mut line = BasinLine::new(spec(2.0, 7), &[outline_of(-20.0, 20.0, 0.0)], N);
        // A line with a loop.
        for k in 0..=60 {
            let t = k as f64 / 60.0;
            let a = t * std::f64::consts::TAU * 1.2;
            line.push(lonlat_to_dir(
                -10.0 + 20.0 * t + 3.0 * a.sin(),
                3.0 - 3.0 * a.cos(),
            ));
        }
        let window = basin_window(&line.rings, line.width, N);
        let chain = chain_cells(&line.rivers[0], &window);
        let side = window.cells;
        for (k, &c) in chain.iter().enumerate() {
            if let Some(&next) = chain.get(k + 1) {
                assert!(touch(side, c, next) && c != next, "cell {k}");
            }
            for &later in chain.iter().skip(k + 2) {
                assert!(!touch(side, c, later), "cell {k} touches a later cell");
            }
        }
    }

    #[test]
    fn a_line_of_one_point_is_not_a_river() {
        // A line of one point is not a river, so the area is as with no
        // river.
        let area = BasinLine::new(spec(2.0, 7), &[outline_of(-20.0, 20.0, 0.0)], N);
        let plain = basin(&ground(), &area);
        assert!(plain.net.as_ref().unwrap().chains.is_empty());
        let mut line = area.clone();
        line.push(lonlat_to_dir(0.0, 0.0));
        assert!(basin(&ground(), &line).rects == plain.rects);
        // A river outside the area is not used either, and an area of no
        // width makes no basin.
        let mut line = area.clone();
        line.push(lonlat_to_dir(30.0, 0.0));
        line.push(lonlat_to_dir(40.0, 0.0));
        let cut = basin(&ground(), &line);
        assert!(cut.rects == plain.rects);
        let flat = [
            lonlat_to_dir(0.0, 0.0),
            lonlat_to_dir(10.0, 0.0),
            lonlat_to_dir(5.0, 0.0),
        ];
        let line = BasinLine::new(spec(2.0, 7), &[flat.to_vec()], N);
        assert!(!line.has_area());
    }

    /// A basin in the outline of `outline_of(-20.0, 20.0, 0.0)`. Each river
    /// goes through places of longitude and latitude, in degrees.
    fn rivers_of(n: usize, spec: BasinSpec, rivers: &[&[(f64, f64)]]) -> BasinLine {
        let mut line = BasinLine::new(spec, &[outline_of(-20.0, 20.0, 0.0)], n);
        for places in rivers {
            line.begin_river();
            line.push(lonlat_to_dir(places[0].0, places[0].1));
            for pair in places.windows(2) {
                let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
                let steps = ((x1 - x0).hypot(y1 - y0) / 0.25).ceil() as usize;
                for k in 1..=steps {
                    let t = k as f64 / steps as f64;
                    line.push(lonlat_to_dir(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t));
                }
            }
        }
        line
    }

    /// The cell where the water of a cell leaves the basin.
    fn outlet_of(net: &BasinNet, i: usize) -> usize {
        let mut at = i;
        while net.receiver[at] != OUT {
            let to = net.receiver[at] as usize;
            assert!(net.inside[to], "cell {at} drains out of the basin");
            at = to;
        }
        at
    }

    /// The main river along the equator, from 15 degrees west out of the
    /// outline at 20 degrees east.
    const TRUNK: &[(f64, f64)] = &[(-15.0, 0.0), (21.0, 0.0)];

    #[test]
    fn two_separate_rivers_each_keep_their_line_and_outlet() {
        // The second river leaves the outline to the north.
        let line = rivers_of(N, spec(2.0, 7), &[TRUNK, &[(5.0, 3.0), (5.0, 10.0)]]);
        let net = basin(&ground(), &line).net.unwrap();
        let side = net.window.cells;
        let cell = cell_angle(&net.window);
        assert_eq!(net.chains.len(), 2);
        assert_eq!(net.ends, [OUT, OUT]);
        for (k, chain) in net.chains.iter().enumerate() {
            assert!(chain.len() >= 2, "river {k}");
            for &c in chain {
                let (d, _) = net.rivers[k].nearest(net.window.cell_dir(c % side, c / side));
                assert!(d <= cell, "river {k} is {} cells off", d / cell);
            }
        }
        let outlets = [
            *net.chains[0].last().unwrap(),
            *net.chains[1].last().unwrap(),
        ];
        let (_, lat) = dir_to_lonlat(net.window.cell_dir(outlets[1] % side, outlets[1] / side));
        assert!(lat > 7.0, "the second outlet is at {lat} degrees");
        let mut cells = [0; 2];
        for i in (0..net.inside.len()).filter(|&i| net.inside[i]) {
            let at = outlet_of(&net, i);
            let k = outlets.iter().position(|&o| o == at);
            cells[k.unwrap_or_else(|| panic!("cell {i} drains to {at}"))] += 1;
        }
        // Each river drains ground beside its own cells.
        for (k, &drained) in cells.iter().enumerate() {
            assert!(drained > net.chains[k].len(), "{cells:?}");
        }
    }

    /// A tributary from the north that ends on the main river.
    const TRIBUTARY: &[(f64, f64)] = &[(0.0, 6.5), (0.0, 0.0)];

    #[test]
    fn a_river_that_ends_on_another_joins_it() {
        for n in [N, 2048] {
            let line = rivers_of(n, spec(2.0, 7), &[TRUNK, TRIBUTARY]);
            let net = basin(&ground_of(n), &line).net.unwrap();
            let end = net.ends[1];
            assert!(net.chains[0].contains(&(end as usize)), "face size {n}");
            let levels: Vec<f64> = net.chains[1].iter().map(|&c| net.levels[c]).collect();
            assert!(levels.windows(2).all(|w| w[1] < w[0]), "{levels:?}");
            let last = levels[levels.len() - 1];
            assert!(
                last >= net.levels[end as usize] + RIVER_STEP,
                "face size {n}"
            );
            let outlet = *net.chains[0].last().unwrap();
            for i in (0..net.inside.len()).filter(|&i| net.inside[i]) {
                assert_eq!(outlet_of(&net, i), outlet, "face size {n}, cell {i}");
            }
        }
    }

    #[test]
    fn a_river_outside_the_outline_is_not_used() {
        let ground = ground();
        let alone = basin(&ground, &rivers_of(N, spec(2.0, 7), &[TRUNK]));
        let outside: &[(f64, f64)] = &[(30.0, 0.0), (40.0, 0.0)];
        let both = basin(&ground, &rivers_of(N, spec(2.0, 7), &[outside, TRUNK]));
        assert_eq!(both.net.as_ref().unwrap().chains.len(), 1);
        assert!(alone.rects == both.rects);
    }

    #[test]
    fn a_river_that_starts_on_another_has_its_source_off_it() {
        let line = rivers_of(N, spec(2.0, 7), &[TRUNK, &[(0.0, 0.0), (0.0, 10.0)]]);
        let net = basin(&ground(), &line).net.unwrap();
        let cell = cell_angle(&net.window);
        let source = net.rivers[1].points().next().unwrap();
        let (d, _) = net.rivers[0].nearest(source);
        assert!(
            d > JOIN * cell && d < (JOIN + 1.0) * cell,
            "{} cells",
            d / cell
        );
        assert_eq!(net.ends[1], OUT);
        let side = net.window.cells;
        let first = net.chains[1][0];
        assert!(!net.chains[0].iter().any(|&c| touch(side, c, first)));
    }

    #[test]
    fn each_river_is_cut_into_the_texels() {
        let ground = ground();
        let line = rivers_of(N, spec(2.0, 7), &[TRUNK, TRIBUTARY]);
        let after = apply(&ground, &basin(&ground, &line));
        let texel = 90.0 / N as f64;
        let at = |lon: f64| f64::from(after.sample(lonlat_to_dir(lon, 3.0)));
        let bed = (-2..=2)
            .map(|k| at(0.5 * texel * f64::from(k)))
            .fold(f64::MAX, f64::min);
        for side in [-4.0, 4.0] {
            let bank = at(side * texel);
            assert!(
                bed < bank,
                "the bed is {bed}, the ground {side} texels to the side {bank}"
            );
        }
    }

    #[test]
    fn a_basin_that_stops_is_none() {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

        let ground = ground();
        let line = rivers_of(N, spec(2.0, 7), &[TRUNK, TRIBUTARY]);
        let calls = AtomicUsize::new(0);
        let whole = basin_until(&ground, &line, None, &|| {
            calls.fetch_add(1, Relaxed);
            false
        })
        .unwrap();
        assert!(whole.rects == basin(&ground, &line).rects);
        let calls = calls.into_inner();
        assert!(calls > 5);
        // The basin stops at each check.
        for last in [0, 1, calls / 2, calls - 1] {
            let count = AtomicUsize::new(0);
            let stop = || count.fetch_add(1, Relaxed) >= last;
            assert!(basin_until(&ground, &line, None, &stop).is_none());
        }
    }

    /// A square ring of `half` degrees to each side of a place, counter
    /// clockwise or clockwise.
    fn square(lon: f64, lat: f64, half: f64, ccw: bool) -> Vec<V3> {
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        let mut ring = Vec::new();
        for k in 0..4 {
            let ((ax, ay), (bx, by)) = (corners[k], corners[(k + 1) % 4]);
            for s in 0..50 {
                let t = f64::from(s) / 50.0;
                let (x, y) = (ax + (bx - ax) * t, ay + (by - ay) * t);
                ring.push(lonlat_to_dir(lon + half * x, lat + half * y));
            }
        }
        if !ccw {
            ring.reverse();
        }
        ring
    }

    fn perimeter(ring: &[V3]) -> f64 {
        (0..ring.len())
            .map(|k| angle(ring[k], ring[(k + 1) % ring.len()]))
            .sum()
    }

    #[test]
    fn the_width_of_an_area_with_a_hole_does_not_depend_on_the_ring_direction() {
        let (outer, hole) = (square(0.0, 0.0, 10.0, true), square(0.0, 0.0, 4.0, true));
        // The two rings have the same center, so they have the same plane.
        let area = |ring: &Vec<V3>| area_width(std::slice::from_ref(ring)) * perimeter(ring);
        let want = (area(&outer) - area(&hole)) / (perimeter(&outer) + perimeter(&hole));
        for (a, b) in [(true, true), (true, false), (false, true), (false, false)] {
            let (outer, hole) = (square(0.0, 0.0, 10.0, a), square(0.0, 0.0, 4.0, b));
            for rings in [[outer.clone(), hole.clone()], [hole, outer]] {
                let width = area_width(&rings);
                assert!((width - want).abs() < 1e-9 * want, "{width} {want}");
            }
        }
    }

    #[test]
    fn the_texels_in_a_hole_do_not_change() {
        let hole = square(-5.0, 3.0, 2.5, true);
        let line = BasinLine::new(spec(2.0, 7), &[outline_of(-20.0, 20.0, 0.0), hole], N);
        let map = ground();
        let cut = basin(&map, &line);
        assert!(!cut.rects.is_empty());
        let after = apply(&map, &cut);
        for i in 0..=20 {
            for j in 0..=20 {
                let lon = -5.0 + 2.4 * (f64::from(i) / 10.0 - 1.0);
                let lat = 3.0 + 2.4 * (f64::from(j) / 10.0 - 1.0);
                let p = lonlat_to_dir(lon, lat);
                assert_eq!(after.sample(p), map.sample(p), "{lon} {lat}");
            }
        }
    }

    /// The longitude of each cell of each river of a basin.
    fn chain_lons(net: &BasinNet) -> Vec<Vec<f64>> {
        let side = net.window.cells;
        (net.chains.iter())
            .map(|chain| {
                (chain.iter())
                    .map(|&c| dir_to_lonlat(net.window.cell_dir(c % side, c / side)).0)
                    .collect()
            })
            .collect()
    }

    /// The longitude of each outlet of a basin.
    fn outlet_lons(net: &BasinNet) -> Vec<f64> {
        let side = net.window.cells;
        (net.outlets.iter())
            .map(|&c| dir_to_lonlat(net.window.cell_dir(c % side, c / side)).0)
            .collect()
    }

    #[test]
    fn each_part_with_no_river_gets_a_network() {
        let rings = [square(-15.0, 0.0, 7.0, true), square(15.0, 0.0, 7.0, false)];
        let line = BasinLine::new(spec(2.0, 7), &rings, N);
        let cut = basin(&ground(), &line);
        let lons = outlet_lons(cut.net.as_ref().unwrap());
        assert!(lons.iter().any(|&lon| lon < 0.0));
        assert!(lons.iter().any(|&lon| lon > 0.0));
    }

    #[test]
    fn a_drawn_river_takes_all_the_water_of_its_part_on_flat_ground() {
        let rings = [square(-15.0, 0.0, 7.0, true), square(15.0, 0.0, 7.0, true)];
        let mut line = BasinLine::new(spec(2.0, 7), &rings, N);
        for k in 0..=20 {
            line.push(lonlat_to_dir(-20.0 + 13.0 * f64::from(k) / 20.0, 0.0));
        }
        let cut = basin(&ground(), &line);
        let net = cut.net.as_ref().unwrap();
        // The drawn river is the only river, and the other part has its own
        // outlets.
        let lons = chain_lons(net);
        assert_eq!(lons.len(), 1);
        assert!(lons[0].iter().all(|&lon| lon < 0.0));
        let outlets = outlet_lons(net);
        assert!(!outlets.is_empty());
        assert!(outlets.iter().all(|&lon| lon > 0.0));
    }
}
