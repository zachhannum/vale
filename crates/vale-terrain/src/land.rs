//! The land brush.
//!
//! The user paints an area. Add makes the sea in the area into land, and
//! Subtract makes the land in it into sea. The new shore is the edge of the
//! painted area, and with a roughness above 0, noise moves it.

use crate::area::{AreaGrid, Plane, euclid, flood, transposed};
use crate::coast::{CoastProfile, Shelf};
use crate::cube::{Elevation, FACES};
use crate::heightmap::{Heightmap, Limits, TexelRect, noise3, noise3x};
use crate::line::smoothstep;
use crate::math::{V3, add, normalize, scale};
use crate::par;

/// The range of the roughness, and its default.
pub const LAND_ROUGHNESS_RANGE: (f64, f64) = (0.0, 1.0);
pub const LAND_ROUGHNESS: f64 = 0.0;
/// The range of the noise of the shelf, and its default.
pub const LAND_SHELF_NOISE_RANGE: (f64, f64) = (0.0, 1.0);
pub const LAND_SHELF_NOISE: f64 = 0.4;
/// The most cells of the grid of the area.
const MOST_NODES: f64 = 3_000_000.0;
/// The largest move of the shore, and the size of the largest bays, in brush
/// radii.
const BAY_DEPTH: f64 = 1.1;
const BAY_SIZE: f64 = 0.9;
/// How far a second noise moves the places of the bays, in bay sizes. The
/// capes then lean and hook.
const BAY_BEND: f64 = 0.35;
/// The size of the stretches of the coast that are more or less rough, in
/// brush radii.
const STRETCH_SIZE: f64 = 2.2;
/// The weight of each octave of the bays relative to the one before it, and
/// how much it changes from a smooth stretch to a rough one.
const GAIN: f64 = 0.62;
const GAIN_CHANGE: f64 = 0.2;
/// The size of the lines that the inlets follow, in brush radii, the
/// largest half-width of an inlet as a part of that size, and the depth of an
/// inlet as a part of `BAY_DEPTH`.
const INLET_SIZE: f64 = 0.7;
const INLET_WIDTH: f64 = 0.12;
const INLET_DEPTH: f64 = 0.55;
/// The height of the plain far from the shore, in meters, how much it
/// changes, and the size of its swells in kilometers.
const PLAIN_M: f64 = 25.0;
const SWELL_M: f64 = 18.0;
const SWELL_KM: f64 = 140.0;
/// How much the width of the shelf changes, and over what distance in
/// kilometers.
const WIDE: f64 = 0.6;
const WIDE_KM: f64 = 260.0;
/// The size of the largest features of the noise of the shelf, in widths of
/// the shelf, and the weight of each octave relative to the one before it, for
/// the edge and for the floor. A larger weight at the edge breaks the slope
/// into lumps.
const SHELF_SIZE: f64 = 2.0;
const EDGE_GAIN: f64 = 0.5;
const BANK_GAIN: f64 = 0.55;
/// How far the full noise moves the edge of the shelf, in widths of the
/// shelf, and how much it changes the depth of the shelf.
const SHELF_EDGE: f64 = 0.9;
const SHELF_DEPTH: f64 = 0.7;
/// The smallest width of the shelf relative to its profile.
const SHELF_LEAST: f64 = 0.15;
const SALT_EDGE: u32 = 0x4a0b_c6e1;
const SALT_BANK: u32 = 0x0d57_39f3;
const SALT_BAY: u32 = 0x51a7_c0a5;
const SALT_BEND: u32 = 0x3d95_70e1;
const SALT_INLET: u32 = 0x64f2_0b8d;
const SALT_STRETCH: u32 = 0x2f0e_91d3;
const SALT_SWELL: u32 = 0x7c33_18eb;
const SALT_WIDE: u32 = 0x1b86_d42f;

/// The settings of a land stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct LandArea {
    /// The rings of the painted area, by the even-odd rule.
    pub rings: Vec<Vec<V3>>,
    /// The stroke makes land into sea. Else it makes sea into land.
    pub subtract: bool,
    /// The radius of the brush, in radians. It sets the size of the bays and
    /// the width of the shelf.
    pub radius: f64,
    /// 0 keeps the shore on the edge of the area. 1 gives the largest bays
    /// and capes.
    pub roughness: f64,
    /// 0 gives a smooth shelf. 1 gives the most uneven edge and floor.
    pub shelf_noise: f64,
    pub seed: u32,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    pub limits: Limits,
}

impl LandArea {
    /// The largest move of the shore, in radians.
    fn bay_depth(&self) -> f64 {
        self.roughness * BAY_DEPTH * self.radius
    }
}

/// The new shore of a painted area, ready to lay.
#[derive(Clone, Debug)]
pub struct Land {
    area: LandArea,
    /// The distance to the edge of the paint.
    grid: AreaGrid,
    edge: Edge,
    /// The cells of the sea that reach the ground around the paint, or for
    /// Subtract, the cells of the new sea that reach the paint. The noise
    /// cut off each other cell, and it is on the other side of the shore.
    /// Empty with a roughness of 0.
    open: Vec<bool>,
    /// The distance of each cell to the shore, in radians.
    shore: Vec<f64>,
    profile: CoastProfile,
    octaves: u32,
    /// The octaves of the noise of the shelf.
    shelf_octaves: u32,
    elevation: Elevation,
}

impl Land {
    /// Builds the shore of an area. `map` holds the ground from before the
    /// stroke.
    pub fn new(area: LandArea, map: &Heightmap) -> Land {
        Land::new_until(area, map, &|| false).expect("the build does not stop")
    }

    /// Builds the shore, as `new` does. When `stop` returns true, the build
    /// stops and gives `None`.
    pub fn new_until(
        area: LandArea,
        map: &Heightmap,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<Land> {
        let (low, high) = LAND_ROUGHNESS_RANGE;
        let area = LandArea {
            roughness: area.roughness.clamp(low, high),
            shelf_noise: (area.shelf_noise)
                .clamp(LAND_SHELF_NOISE_RANGE.0, LAND_SHELF_NOISE_RANGE.1),
            world_km: area.world_km.max(1.0),
            radius: area.radius.max(1e-6),
            ..area
        };
        let texel = std::f64::consts::FRAC_PI_2 / map.face_size() as f64;
        let elevation = map.elevation();
        let profile = CoastProfile::new(area.radius * area.world_km);
        let deepest = elevation.min.abs().max(elevation.max.abs());
        let reach =
            profile.reach_km(deepest, 1.0 + WIDE + SHELF_EDGE * area.shelf_noise) / area.world_km;
        let pad = area.bay_depth() + reach.min(1.0) + 4.0 * texel;
        let grid = AreaGrid::new(
            Plane::whole(middle(&area.rings)),
            &area.rings,
            pad,
            |[x0, y0, x1, y1]| {
                let cells = |cell: f64| {
                    ((x1 - x0 + 2.0 * pad) / cell).ceil() * ((y1 - y0 + 2.0 * pad) / cell).ceil()
                };
                let mut cell = texel;
                while cells(cell) > MOST_NODES {
                    cell *= 2.0;
                }
                cell
            },
        );
        if stop() {
            return None;
        }
        let edge = Edge::new(&area.rings, &grid);
        // The noise has features down to two texels.
        let octaves =
            |size: f64| ((size / (2.0 * texel)).max(1.0).log2().floor() as u32 + 1).min(10);
        let mut land = Land {
            octaves: octaves(BAY_SIZE * area.radius),
            shelf_octaves: octaves(SHELF_SIZE * profile.shelf_km / area.world_km),
            area,
            grid,
            edge,
            open: Vec::new(),
            shore: Vec::new(),
            profile,
            elevation,
        };
        let (nx, ny) = land.grid.size;
        let inside: Vec<bool> = land.grid.signed.iter().map(|&d| d > 0.0).collect();
        let mut taken = inside.clone();
        if land.area.roughness > 0.0 {
            let far = euclid(&inside, nx, ny);
            let cell = land.grid.cell;
            land.grid.signed = par::cells(nx * ny, |k| {
                if inside[k] {
                    far[k] * cell
                } else {
                    -far[k] * cell
                }
            });
            if stop() {
                return None;
            }
            let signed = &land.grid.signed;
            taken = par::cells(nx * ny, |k| land.rough(signed[k], land.dir(k)) > 0.0);
            land.open = land.open(&inside, &taken);
            let side = land.area.subtract;
            taken = land.open.iter().map(|&open| open == side).collect();
        }
        if stop() {
            return None;
        }
        // The ground that the stroke takes is only the sea for Add, and only
        // the land for Subtract.
        let sea = elevation.sea_level();
        let new = par::cells(nx * ny, |k| {
            taken[k] && (u32::from(map.sample(land.dir(k))) >= sea) == land.area.subtract
        });
        let cell = land.grid.cell;
        land.shore = euclid(&new, nx, ny);
        for d in &mut land.shore {
            *d *= cell;
        }
        land.round(&new);
        (!stop()).then_some(land)
    }

    /// The settings, inside their limits.
    pub fn area(&self) -> &LandArea {
        &self.area
    }

    /// Rounds the lines of equal distance far from the shore. The edge of the
    /// shelf then does not repeat each cape. `new` has the cells of the new
    /// ground.
    fn round(&mut self, new: &[bool]) {
        let (nx, ny) = self.grid.size;
        let shelf = self.profile.shelf_km / self.area.world_km;
        let reach = (0.35 * shelf / self.grid.cell) as usize;
        if reach == 0 {
            return;
        }
        // Past the reach of the shelf, the distance has no effect on the mean.
        let most = 1e3 * shelf;
        let shore = &self.shore;
        let mut mean = par::cells(nx * ny, |k| {
            let d = shore[k].min(most);
            if new[k] { -d } else { d }
        });
        for _ in 0..2 {
            mean = transposed(&box_mean(&mean, nx, reach), nx);
            mean = transposed(&box_mean(&mean, ny, reach), ny);
        }
        self.shore = par::cells(nx * ny, |k| {
            let d = shore[k];
            let mean = if new[k] { -mean[k] } else { mean[k] };
            let part = smoothstep(0.15 * shelf, 0.9 * shelf, d);
            d + part * (mean.max(0.0) - d)
        });
    }

    /// The direction of cell `k` of the grid.
    fn dir(&self, k: usize) -> V3 {
        let g = &self.grid;
        let (i, j) = (k % g.size.0, k / g.size.0);
        g.plane.dir_at(
            g.origin.0 + i as f64 * g.cell,
            g.origin.1 + j as f64 * g.cell,
        )
    }

    /// The distance `d` to the edge of the paint with the bays and the capes
    /// of the noise at `p`.
    fn rough(&self, d: f64, p: V3) -> f64 {
        let r = self.area.radius;
        let most = self.area.bay_depth();
        if most <= 0.0 || d.abs() >= most {
            return d;
        }
        let seed = self.area.seed;
        let at = |size: f64| scale(p, 1.0 / (size * r));
        let stretch = noise3x(at(STRETCH_SIZE), seed ^ SALT_STRETCH);
        let bend = noise3(at(BAY_SIZE), seed ^ SALT_BEND);
        let mut q = add(at(BAY_SIZE), scale(bend, BAY_BEND));
        let (mut sum, mut total) = (0.0, 0.0);
        let mut weight = 1.0;
        for octave in 0..self.octaves {
            let seed = seed ^ SALT_BAY ^ octave.wrapping_add(1).wrapping_mul(0x6d2b_79f5);
            sum += weight * noise3x(q, seed);
            total += weight;
            q = scale(turned(q), 2.0);
            weight *= GAIN + GAIN_CHANGE * stretch;
        }
        let bays = (0.75 + 0.35 * stretch) * 1.6 * sum / total;
        // An inlet follows a bent line where a noise is zero, on some
        // stretches. It gets narrower inland.
        let small = noise3(scale(turned(at(BAY_SIZE)), 5.0), seed ^ SALT_BEND);
        let line = add(at(1.0), add(scale(bend, 0.12), scale(small, 0.05)));
        let line = noise3x(scale(turned(line), 1.0 / INLET_SIZE), seed ^ SALT_INLET);
        let some = noise3x(at(1.3), seed ^ SALT_INLET ^ 1);
        let inland = if self.area.subtract { -d } else { d } / most;
        let wide = INLET_WIDTH * smoothstep(0.0, 0.6, some) * (0.7 - inland).clamp(0.0, 1.0);
        let inlet = if wide > 0.0 {
            (1.0 - line.abs() / wide).max(0.0).sqrt()
        } else {
            0.0
        };
        let sea = if self.area.subtract { 1.0 } else { -1.0 };
        // The noise fades out where it can move the shore no more.
        let fade = 1.0 - (d / most).powi(4);
        d + most * fade * (bays + sea * INLET_DEPTH * inlet).clamp(-1.0, 1.0)
    }

    /// The change of the width and of the depth of the shelf at `p` by its
    /// noise.
    fn uneven(&self, p: V3) -> [f64; 2] {
        let part = self.area.shelf_noise;
        if part <= 0.0 {
            return [0.0; 2];
        }
        let size = SHELF_SIZE * self.profile.shelf_km / self.area.world_km;
        let sum = |salt: u32, gain: f64| {
            let mut q = turned(scale(p, 1.0 / size));
            let (mut sum, mut total, mut weight) = (0.0, 0.0, 1.0);
            for octave in 0..self.shelf_octaves {
                let salt = salt ^ octave.wrapping_add(1).wrapping_mul(0x6d2b_79f5);
                sum += weight * noise3x(q, self.area.seed ^ salt);
                total += weight;
                q = scale(turned(q), 2.0);
                weight *= gain;
            }
            (1.6 * sum / total).clamp(-1.0, 1.0) * part
        };
        [
            SHELF_EDGE * sum(SALT_EDGE, EDGE_GAIN),
            SHELF_DEPTH * sum(SALT_BANK, BANK_GAIN),
        ]
    }

    /// The cells of `open`. Add fills each pool of sea that does not reach
    /// the ground around the paint. For Subtract, land outside the paint that
    /// does not touch the new sea in the paint stays land.
    fn open(&self, inside: &[bool], taken: &[bool]) -> Vec<bool> {
        let side = self.area.subtract;
        // The noise does not reach the sea past the largest bay.
        let most = self.area.bay_depth();
        let mut open: Vec<bool> = if side {
            (inside.iter().zip(taken))
                .map(|(&inside, &taken)| inside && taken)
                .collect()
        } else {
            self.grid.signed.iter().map(|&d| d <= -most).collect()
        };
        let start = (0..open.len()).filter(|&k| open[k]).collect();
        flood(start, self.grid.size, |k| {
            taken[k] == side && !std::mem::replace(&mut open[k], true)
        });
        open
    }

    /// True if the area with its new shore holds the place `(x, y)` of the
    /// plane, at direction `p`.
    fn takes(&self, x: f64, y: f64, p: V3) -> bool {
        let g = &self.grid;
        let inside = self.edge.inside(g, x, y);
        if self.area.roughness <= 0.0 {
            return inside;
        }
        let d = crate::area::bilinear(&g.signed, g.origin, g.cell, g.size, x, y);
        let d = if inside { d.max(0.0) } else { d.min(0.0) };
        let (nx, ny) = g.size;
        let i = (((x - g.origin.0) / g.cell) as usize).min(nx - 2);
        let j = (((y - g.origin.1) / g.cell) as usize).min(ny - 2);
        let k = j * nx + i;
        let open = [k, k + 1, k + nx, k + nx + 1].iter().any(|&k| self.open[k]);
        let taken = self.rough(d, p) > 0.0;
        // A place that touches no open cell is cut off.
        if taken == self.area.subtract && !open {
            !taken
        } else {
            taken
        }
    }

    fn level_of(&self, start: u16, p: V3) -> u16 {
        let g = &self.grid;
        let (x, y) = g.plane.to_plane(p);
        if x < g.origin.0 || y < g.origin.1 || x > g.end.0 || y > g.end.1 {
            return start;
        }
        let sea = self.elevation.sea_level();
        let (subtract, land) = (self.area.subtract, u32::from(start) >= sea);
        // Add changes only the sea, and Subtract changes only the land.
        if land != subtract || !(1..=65535).contains(&sea) {
            return start;
        }
        let old_m = self.elevation.meters(start);
        let km = self.area.world_km;
        let far = crate::area::bilinear(&self.shore, g.origin, g.cell, g.size, x, y) * km;
        let noise =
            |size_km: f64, salt: u32| noise3x(scale(p, km / size_km), self.area.seed ^ salt);
        let shelf = || {
            let noise = noise(WIDE_KM, SALT_WIDE) + 0.4 * noise(0.3 * WIDE_KM, SALT_WIDE);
            let [edge, bank] = self.uneven(p);
            Shelf {
                wide: (1.0 + WIDE * noise / 1.4 + edge).max(SHELF_LEAST),
                deep: 1.0 + bank,
            }
        };
        let new = self.takes(x, y, p);
        let new_m = match (new, subtract) {
            (true, false) => {
                let swell = noise(SWELL_KM, SALT_SWELL) + 0.4 * noise(0.4 * SWELL_KM, SALT_SWELL);
                self.profile.plain_m(far, PLAIN_M + SWELL_M * swell)
            }
            (true, true) => self.profile.shelf_m(far, shelf()),
            (false, false) => self.profile.floor_m(far, shelf(), old_m),
            (false, true) => self.profile.behind_m(far, old_m),
        };
        // A small step of the range can put a low height on the wrong side.
        let level = u32::from(self.elevation.level(new_m));
        let level = if new != subtract {
            level.max(sea)
        } else {
            level.min(sea - 1)
        };
        let new = (self.area.limits).apply(f64::from(start), f64::from(level));
        new as u16
    }

    /// The rectangle of each face that holds the texels of the area and of
    /// the blend around it.
    pub fn rects(&self, map: &Heightmap) -> [Option<TexelRect>; FACES] {
        self.grid.rects(map)
    }
}

/// A noise place turned around a fixed axis. Without the turns, the octaves of a
/// noise line up, and the coast gets straight runs along the axes.
fn turned([x, y, z]: V3) -> V3 {
    [
        0.36 * x + 0.48 * y - 0.8 * z,
        -0.8 * x + 0.6 * y,
        0.48 * x + 0.64 * y + 0.6 * z,
    ]
}

/// The mean of each cell and the `reach` cells on both sides of it, along the
/// rows. Past an end of a row, the last cell repeats.
fn box_mean(v: &[f64], width: usize, reach: usize) -> Vec<f64> {
    let mut out = vec![0.0; v.len()];
    par::rows(&mut out, width, |j, row| {
        let v = &v[j * width..][..width];
        let at = |i: i64| v[i.clamp(0, width as i64 - 1) as usize];
        let reach = reach as i64;
        let mut sum: f64 = (-reach..=reach).map(at).sum();
        for (i, out) in (0..).zip(row) {
            *out = sum / (2 * reach + 1) as f64;
            sum += at(i + reach + 1) - at(i - reach);
        }
    });
    out
}

/// The middle of the points of the rings, as a unit direction.
fn middle(rings: &[Vec<V3>]) -> V3 {
    let sum = rings.iter().flatten().fold([0.0; 3], |a, &p| add(a, p));
    if sum.iter().any(|c| c.abs() > 1e-9) {
        normalize(sum)
    } else {
        rings
            .iter()
            .flatten()
            .next()
            .copied()
            .unwrap_or([0.0, 0.0, 1.0])
    }
}

/// A segment of a ring, from its first end to its last.
type Segment = [(f64, f64); 2];

/// The segments of the rings by the cells of the grid that they touch, for
/// the exact side of a place.
#[derive(Clone, Debug)]
struct Edge {
    /// The first segment of each cell in `segments`, and the end.
    first: Vec<u32>,
    segments: Vec<Segment>,
}

impl Edge {
    fn new(rings: &[Vec<V3>], grid: &AreaGrid) -> Edge {
        let (nx, ny) = grid.size;
        let place = |p: (f64, f64)| {
            (
                (p.0 - grid.origin.0) / grid.cell,
                (p.1 - grid.origin.1) / grid.cell,
            )
        };
        let index = |v: f64, n: usize| (v.max(0.0) as usize).min(n - 1);
        let mut found: Vec<(u32, Segment)> = Vec::new();
        for ring in rings {
            let ring: Vec<(f64, f64)> = ring.iter().map(|&p| grid.plane.to_plane(p)).collect();
            for (k, &a) in ring.iter().enumerate() {
                let b = ring[(k + 1) % ring.len()];
                let (u, v) = (place(a), place(b));
                for j in index(u.1.min(v.1), ny)..=index(u.1.max(v.1), ny) {
                    // The part of the segment over the row of cells.
                    let along = |y: f64| {
                        let t = (y - u.1) / (v.1 - u.1);
                        if t.is_finite() {
                            t.clamp(0.0, 1.0)
                        } else {
                            0.0
                        }
                    };
                    let (mut t0, mut t1) = (along(j as f64), along(j as f64 + 1.0));
                    if (u.1 - v.1).abs() < 1e-9 {
                        (t0, t1) = (0.0, 1.0);
                    }
                    let (x0, x1) = (u.0 + t0 * (v.0 - u.0), u.0 + t1 * (v.0 - u.0));
                    let from = index(x0.min(x1) - 1e-6, nx);
                    for i in from..=index(x0.max(x1) + 1e-6, nx) {
                        found.push(((j * nx + i) as u32, [a, b]));
                    }
                }
            }
        }
        found.sort_by_key(|f| f.0);
        let mut first = vec![0; nx * ny + 1];
        for (cell, _) in &found {
            first[*cell as usize + 1] += 1;
        }
        for k in 0..nx * ny {
            first[k + 1] += first[k];
        }
        Edge {
            first,
            segments: found.into_iter().map(|f| f.1).collect(),
        }
    }

    /// True if the place `(x, y)` is inside the rings: the side of the near
    /// corner of its cell, and the number of segments between them.
    fn inside(&self, grid: &AreaGrid, x: f64, y: f64) -> bool {
        let (nx, ny) = grid.size;
        let index = |v: f64, n: usize| (v.max(0.0) as usize).min(n - 1);
        let i = index((x - grid.origin.0) / grid.cell, nx);
        let j = index((y - grid.origin.1) / grid.cell, ny);
        let cell = j * nx + i;
        let mut inside = grid.signed[cell] > 0.0;
        let corner = (
            grid.origin.0 + i as f64 * grid.cell,
            grid.origin.1 + j as f64 * grid.cell,
        );
        let part = self.first[cell] as usize..self.first[cell + 1] as usize;
        for &segment in &self.segments[part] {
            inside ^= crosses(corner, (x, y), segment);
        }
        inside
    }
}

/// True if the way from `p` to `q` crosses the segment. A point on a line
/// counts for one side of it, so a way through the end of two segments
/// crosses one of them.
fn crosses(p: (f64, f64), q: (f64, f64), [a, b]: Segment) -> bool {
    let left = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0) > 0.0
    };
    left(p, q, a) != left(p, q, b) && left(a, b, p) != left(a, b, q)
}

impl Heightmap {
    /// Lays a new shore on `ground`, or on the ground from before the stroke
    /// if `ground` is `None`. Returns the rectangle of each face that holds
    /// the texels that changed.
    pub fn land(&mut self, land: &Land, ground: Option<&Heightmap>) -> [Option<TexelRect>; FACES] {
        self.land_until(land, ground, &|| false)
            .expect("the change does not stop")
    }

    /// Lays a new shore, as `land` does, and stops when `stop` returns true.
    /// A change that stops gives `None`, and it can leave a part of its
    /// texels laid.
    pub fn land_until(
        &mut self,
        land: &Land,
        ground: Option<&Heightmap>,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<[Option<TexelRect>; FACES]> {
        let rects = [land.rects(self)];
        let level_of = |start, p| land.level_of(start, p);
        self.lay_over_until(&rects, ground, level_of, stop)
            .map(|(_, touched)| touched)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    const KM: f64 = 6371.0;
    const N: usize = 256;

    /// A star of about `size` degrees around a point of an edge of a face.
    fn ring(size: f64) -> Vec<V3> {
        (0..90)
            .map(|k| {
                let a = std::f64::consts::TAU * f64::from(k) / 90.0;
                let r = size * (1.0 + 0.3 * (3.0 * a).sin());
                lonlat_to_dir(45.0 + r * a.cos(), 5.0 + r * a.sin())
            })
            .collect()
    }

    fn area(size: f64, subtract: bool, roughness: f64) -> LandArea {
        LandArea {
            rings: vec![ring(size)],
            subtract,
            radius: 300.0 / KM,
            roughness,
            shelf_noise: LAND_SHELF_NOISE,
            seed: 3,
            world_km: KM,
            limits: Limits::default(),
        }
    }

    /// Sea and land in the painted area, with heights from -4,000 to 2,000 m.
    fn mixed() -> Heightmap {
        let mut map = Heightmap::new(N, 0);
        let e = map.elevation();
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    let p = map.texel_dir(face, x, y);
                    let m = -1000.0 + 3000.0 * (9.0 * p[2]).sin() * (7.0 * p[1]).cos();
                    map.set(face, x, y, e.level(m));
                }
            }
        }
        map
    }

    fn flat(m: f64) -> Heightmap {
        Heightmap::new(N, Elevation::default().level(m))
    }

    fn lay(area: LandArea, before: &Heightmap) -> Heightmap {
        let mut map = before.snapshot();
        let land = Land::new(area, &map);
        map.begin_stroke();
        map.land(&land, None);
        map.end_stroke();
        map
    }

    /// Each texel: its direction, and its levels in the two heightmaps.
    fn texels(a: &Heightmap, b: &Heightmap) -> Vec<(V3, u32, u32)> {
        let n = a.face_size();
        (0..FACES * n * n)
            .map(|k| {
                let (face, y, x) = (k / (n * n), k / n % n, k % n);
                let (i, j) = (x as i64, y as i64);
                let levels = [a, b].map(|map| u32::from(map.get(face, i, j)));
                (a.texel_dir(face, x, y), levels[0], levels[1])
            })
            .collect()
    }

    /// The distance of `p` to the ring in radians, positive inside, from
    /// its segments on the plane around the ring.
    fn signed(ring: &[V3], p: V3) -> f64 {
        let plane = Plane::whole(middle(&[ring.to_vec()]));
        let (x, y) = plane.to_plane(p);
        let (mut nearest, mut inside) = (f64::MAX, false);
        for (k, &a) in ring.iter().enumerate() {
            let (a, b) = (
                plane.to_plane(a),
                plane.to_plane(ring[(k + 1) % ring.len()]),
            );
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let t = ((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy);
            let t = t.clamp(0.0, 1.0);
            nearest = nearest.min((x - a.0 - t * dx).hypot(y - a.1 - t * dy));
            if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / dy * dx {
                inside = !inside;
            }
        }
        if inside { nearest } else { -nearest }
    }

    #[test]
    fn a_smooth_shore_follows_the_edge_of_the_paint_across_a_face_edge() {
        let texel = std::f64::consts::FRAC_PI_2 / N as f64;
        let sea = Elevation::default().sea_level();
        for (subtract, m) in [(false, -4000.0), (true, 900.0)] {
            // The large area reaches far past a quarter of the world.
            for size in [6.0, 60.0] {
                let before = flat(m);
                let after = lay(area(size, subtract, 0.0), &before);
                let ring = ring(size);
                let mut new = 0;
                for (p, _, level) in texels(&before, &after) {
                    let d = signed(&ring, p);
                    if d.abs() < texel {
                        continue;
                    }
                    assert_eq!((level >= sea) != subtract, d > 0.0, "{size} {d}");
                    new += usize::from(d > 0.0);
                }
                assert!(new > 100);
            }
        }
    }

    #[test]
    fn a_grid_with_cells_larger_than_a_texel_keeps_the_exact_shore() {
        let n = 2048;
        let texel = std::f64::consts::FRAC_PI_2 / n as f64;
        let before = Heightmap::new(n, Elevation::default().level(-4000.0));
        let land = Land::new(area(35.0, false, 0.0), &before);
        assert!(land.grid.cell > 1.5 * texel, "{}", land.grid.cell / texel);
        let ring = ring(35.0);
        for k in 0..60_000 {
            // Places close to the edge.
            let at = ring[k % ring.len()];
            let next = ring[(k + 1) % ring.len()];
            let t = (k as f64 * 0.618).fract();
            let off = ((k as f64 * 0.414).fract() - 0.5) * 6.0 * texel;
            let p = add(scale(at, 1.0 - t), scale(next, t));
            let p = normalize(add(p, [0.0, off, off]));
            let d = signed(&ring, p);
            if d.abs() > 0.01 * texel {
                let (x, y) = land.grid.plane.to_plane(p);
                assert_eq!(land.takes(x, y, p), d > 0.0, "{}", d / texel);
            }
        }
    }

    #[test]
    fn add_keeps_the_land_and_subtract_keeps_the_sea() {
        let before = mixed();
        let sea = before.elevation().sea_level();
        for roughness in [0.0, 0.8] {
            for subtract in [false, true] {
                let after = lay(area(12.0, subtract, roughness), &before);
                let mut turned = 0;
                for (_, old, new) in texels(&before, &after) {
                    if (old >= sea) != subtract {
                        assert_eq!(old, new);
                    } else if (new >= sea) == (old >= sea) {
                        // The blend near the shore goes toward the shore.
                        assert!(if subtract { new <= old } else { new >= old });
                    } else {
                        turned += 1;
                    }
                }
                assert!(turned > 100, "{subtract} {roughness}");
            }
        }
    }

    #[test]
    fn ground_far_from_the_paint_does_not_change() {
        let before = mixed();
        for subtract in [false, true] {
            let after = lay(area(6.0, subtract, 1.0), &before);
            let ring = ring(6.0);
            for (p, old, new) in texels(&before, &after) {
                if signed(&ring, p) < -1000.0 / KM {
                    assert_eq!(old, new);
                }
            }
        }
    }

    #[test]
    fn the_shelf_noise_changes_the_sea_floor_by_the_seed_and_keeps_the_shore() {
        let sea = Elevation::default().sea_level();
        for subtract in [false, true] {
            let before = flat(if subtract { 900.0 } else { -4000.0 });
            let shelf = |seed: u32, shelf_noise: f64| {
                let area = LandArea {
                    seed,
                    shelf_noise,
                    ..area(8.0, subtract, 0.0)
                };
                let after = lay(area, &before);
                let texels = texels(&before, &after);
                texels.iter().map(|t| t.2).collect::<Vec<u32>>()
            };
            let (smooth, one, two) = (shelf(3, 0.0), shelf(3, 1.0), shelf(4, 1.0));
            assert!(smooth != one && one != two);
            assert!(one == shelf(3, 1.0));
            for (a, b) in smooth.iter().zip(&one) {
                assert!(if *a >= sea { a == b } else { *b < sea });
            }
        }
    }

    #[test]
    fn roughness_moves_the_shore_by_the_seed_and_leaves_no_pools() {
        let sea = Elevation::default().sea_level();
        for subtract in [false, true] {
            let before = flat(if subtract { 900.0 } else { -4000.0 });
            let rough = |seed: u32, roughness: f64| {
                let area = LandArea {
                    seed,
                    ..area(8.0, subtract, roughness)
                };
                let after = lay(area, &before);
                let texels = texels(&before, &after);
                texels.iter().map(|t| t.2 >= sea).collect::<Vec<bool>>()
            };
            let (smooth, one, two) = (rough(3, 0.0), rough(3, 0.8), rough(4, 0.8));
            assert!(smooth != one && one != two);
            assert!(one == rough(3, 0.8));
        }
        // The sea around new land is one piece.
        let land = Land::new(area(8.0, false, 1.0), &flat(-4000.0));
        let mut dry: Vec<bool> = land.open.iter().map(|&open| !open).collect();
        let raw = |k: usize| land.rough(land.grid.signed[k], land.dir(k)) > 0.0;
        assert!((0..dry.len()).any(|k| dry[k] && !raw(k)), "no pool to fill");
        dry[0] = true;
        flood(vec![0], land.grid.size, |k| {
            !std::mem::replace(&mut dry[k], true)
        });
        assert!(dry.iter().all(|&reached| reached));
    }

    #[test]
    fn equal_strokes_give_equal_results_and_one_undo_step() {
        let before = mixed();
        for subtract in [false, true] {
            let mut one = lay(area(12.0, subtract, 0.5), &before);
            let two = lay(area(12.0, subtract, 0.5), &before);
            assert!(texels(&one, &two).iter().all(|t| t.1 == t.2));
            assert!(texels(&one, &before).iter().any(|t| t.1 != t.2));
            assert!(one.undo());
            assert!(texels(&one, &before).iter().all(|t| t.1 == t.2));
            assert!(!one.can_undo());
        }
    }

    #[test]
    fn the_limits_hold_and_a_range_with_one_side_does_not_change() {
        let before = mixed();
        let e = before.elevation();
        let limits = Limits {
            floor: e.level(-1500.0),
            ceiling: e.level(400.0),
        };
        for subtract in [false, true] {
            let area = LandArea {
                limits,
                ..area(12.0, subtract, 0.0)
            };
            for (_, old, new) in texels(&before, &lay(area, &before)) {
                if limits.holds(f64::from(old)) {
                    assert!(limits.holds(f64::from(new)));
                } else {
                    assert_eq!(old, new);
                }
            }
        }
        for (min, max) in [(10.0, 4000.0), (-4000.0, 0.0)] {
            let mut before = flat(0.0);
            before.set_range(Elevation { min, max }, crate::RangeMode::Keep);
            for subtract in [false, true] {
                let after = lay(area(8.0, subtract, 0.0), &before);
                assert!(texels(&before, &after).iter().all(|t| t.1 == t.2));
            }
        }
    }

    #[test]
    fn a_build_that_stops_gives_nothing() {
        let before = flat(-4000.0);
        assert!(Land::new_until(area(8.0, false, 0.5), &before, &|| true).is_none());
        let land = Land::new(area(8.0, false, 0.5), &before);
        let mut map = before.snapshot();
        assert!(map.land_until(&land, None, &|| true).is_none());
    }
}
