//! The land brush.
//!
//! Add makes the sea under the brush into land, and Subtract makes the land
//! under it into sea. The new shore is the edge of the painted band, and with
//! a roughness above 0, noise moves it. Subtract also takes away the shelf
//! under the paint where no land is near.
//!
//! A stroke has two parts. The bands between the places of the pen, with the
//! noise, give the side of each texel: land or sea. A grid of cells around
//! the pen gives the distances to the new shore, and they give the heights
//! of the plain, the shelf, and the slopes. Each step of the stroke moves
//! the shore only away from the paint, so a stroke with Add only raises
//! the ground, and a stroke with Subtract only lowers it. The steps
//! have no effect on the result.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::area::{Plane, squared_to, transposed};
use crate::coast::{CoastProfile, Shelf};
use crate::cube::{Elevation, FACES};
use crate::heightmap::{Heightmap, Limits, TexelRect, brush_rect, noise3, noise3x};
use crate::line::smoothstep;
use crate::math::{V3, add, angle, arc_motion, cross, dot, length, normalize, scale};
use crate::par;
use crate::seamount::PenPlace;

/// The range of the roughness, and its default.
pub const LAND_ROUGHNESS_RANGE: (f64, f64) = (0.0, 1.0);
pub const LAND_ROUGHNESS: f64 = 0.0;
/// The range of the noise of the shelf, and its default.
pub const LAND_SHELF_NOISE_RANGE: (f64, f64) = (0.0, 1.0);
pub const LAND_SHELF_NOISE: f64 = 0.4;
/// The largest move of the shore, and the size of the largest bays, in brush
/// radii.
const BAY_DEPTH: f64 = 1.1;
const BAY_SIZE: f64 = 0.9;
/// The depth of a bay into the paint, relative to a cape out of it. The
/// middle of the band is then always inside the shore.
const BAY_IN: f64 = 0.6;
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

/// The cells along one side of a tile of the grid, the most tiles of a
/// field, and the most tiles along one side of the field of one band.
const TILE: usize = 32;
const FIELD_TILES: usize = FIELD_SIDE * FIELD_SIDE;
const FIELD_SIDE: usize = 20;
/// The cells along one side of a block, and the blocks along one side of a
/// tile. A plan changes only the blocks that its bands can change.
const BLOCK: usize = 8;
const TILE_BLOCKS: usize = TILE / BLOCK;
/// The radius of a circle that holds a block and the next cells, in widths of
/// a block.
const BLOCK_CIRCLE: f64 = 0.75;
/// The most floats of a field, with one for each block.
#[cfg(feature = "gpu")]
pub(crate) const LAND_FIELD_FLOATS: usize =
    FIELD_TILES * (CELL_FLOATS * TILE * TILE + TILE_BLOCKS * TILE_BLOCKS);
/// The distance to the shore past which the cells alone give the side of a
/// texel, in cells.
const NEAR: f64 = 4.0;
/// The most bands of one plan.
pub(crate) const PLAN_BANDS: usize = 32;
/// The numbers that set the width of a cell: the cells across the widest
/// window of a slow pen, and the part of its half-width that follows the
/// brush, in brush radii.
const WINDOW_CELLS: f64 = 448.0;
const WINDOW_RADII: f64 = 1.8;
/// The distance from the center of the plane of the grid where the stroke
/// gets a new plane, in radians.
const PLANE_REACH: f64 = 0.6;
/// The distance over which the lines of equal distance get round, as a part
/// of the width of the shelf.
const ROUND: f64 = 0.35;
/// The distance over which the steps of the cells get smooth, in cells.
const SMOOTH: usize = 2;

/// The floats of a cell of a field.
const CELL_FLOATS: usize = 4;
/// The deep floor where no deep sea is near, in meters, and its weight
/// relative to a place of the nearest ring.
const DEEP_M: f64 = -4000.0;
const DEEP_WEIGHT: f64 = 0.02;
/// The heights between which the sea floor counts more and more as deep, in
/// meters.
const DEEP_FROM_M: f64 = 1500.0;
const DEEP_TO_M: f64 = 3000.0;
/// The rings of places around a cell that give its deep floor, and the places
/// on each ring. The first ring has the radius of the shelf, and each ring
/// is two times as wide as the one before it.
const DEEP_RINGS: i32 = 5;
const DEEP_PLACES: usize = 12;
/// The cells between two places with a deep floor. The cells between them get
/// a mean.
const DEEP_STEP: usize = 8;
/// The height of the low hills of a new deep floor, in meters.
const DEEP_SWELL_M: f64 = 160.0;
const SALT_DEEP: u32 = 0x35c9_1e67;

/// The part of the largest distance that counts as the largest distance. The
/// mean of equal numbers can be a little smaller than they are.
const IDLE: f32 = 0.999;

static FIELD_IDS: AtomicU64 = AtomicU64::new(1);

/// The settings of a land stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Land {
    /// The stroke makes land into sea. Else it makes sea into land.
    pub subtract: bool,
    /// The radius of the brush, in radians. It sets the size of the bays and
    /// the width of the shelf.
    pub radius: f64,
    /// 0 keeps the shore on the edge of the paint. 1 gives the largest bays
    /// and capes.
    pub roughness: f64,
    /// 0 gives a smooth shelf. 1 gives the most uneven edge and floor.
    pub shelf_noise: f64,
    pub seed: u32,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    pub limits: Limits,
}

/// The paint between two places of the pen.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Band {
    /// The last place, the direction of the band there, and the direction to
    /// its side.
    pub center: V3,
    pub along: V3,
    pub side: V3,
    /// The tangent of the length.
    pub length: f64,
    /// The half-widths at the last place and at the first, in radians.
    pub wide: [f64; 2],
}

impl Band {
    fn new(from: (V3, f64), to: (V3, f64)) -> Band {
        let c = to.0;
        let motion = arc_motion(from.0, c);
        let len = length(motion);
        let along = if len > 0.0 {
            scale(motion, 1.0 / len)
        } else {
            // A band with no length has each direction.
            let other = if c[2].abs() < 0.9 {
                [0.0, 0.0, 1.0]
            } else {
                [1.0, 0.0, 0.0]
            };
            normalize(cross(c, other))
        };
        Band {
            center: c,
            along,
            side: cross(c, along),
            length: len.min(1.0).tan(),
            wide: [to.1, from.1],
        }
    }

    /// The distance of `p` to the edge of the band, in radians. It is
    /// positive inside, and -4 far from the band.
    fn distance(&self, p: V3) -> f64 {
        // On the plane that touches the sphere at the center, the middle of
        // the band is a straight line.
        let c = dot(p, self.center);
        if c < 0.3 {
            return -4.0;
        }
        let (u, v) = (dot(p, self.along) / c, dot(p, self.side) / c);
        let foot = u.clamp(-self.length, 0.0);
        let across = ((u - foot).powi(2) + v * v * (1.0 + foot * foot)).sqrt();
        let part = if self.length > 0.0 {
            -foot / self.length
        } else {
            0.0
        };
        self.wide[0] + (self.wide[1] - self.wide[0]) * part - across.atan2(1.0 + u * foot)
    }

    /// The radius of a circle around the center that holds the band.
    fn circle(&self) -> f64 {
        self.length.atan() + self.wide[0].max(self.wide[1])
    }
}

/// The settings of a stroke on a heightmap, with the numbers that follow
/// from them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shore {
    pub land: Land,
    /// The largest move of the shore, in radians.
    pub most: f64,
    /// The distance to the shore past which no height changes, in radians.
    pub reach: f64,
    /// The angle of one texel step, in radians.
    pub texel: f64,
    pub profile: CoastProfile,
    pub octaves: u32,
    /// The octaves of the noise of the shelf.
    pub shelf_octaves: u32,
    pub elevation: Elevation,
}

/// The noise of the shore at a place.
#[derive(Clone, Copy, Debug)]
struct Bays {
    /// The move of the shore, as a part of the largest move.
    all: f32,
    /// The distance to the line of an inlet, and the width of the inlet at
    /// the edge of the paint, in parts of `INLET_SIZE`.
    line: f32,
    wide: f32,
}

impl Shore {
    fn new(land: Land, face_size: usize, elevation: Elevation) -> Shore {
        let texel = FRAC_PI_2 / face_size as f64;
        // The shader gets the same 32-bit numbers.
        let round = |v: f64| f64::from(v as f32);
        let part = |v: f64, (low, high): (f64, f64)| round(v.clamp(low, high));
        let land = Land {
            radius: round(land.radius.clamp(1e-6, crate::MAX_BRUSH_RADIUS)),
            roughness: part(land.roughness, LAND_ROUGHNESS_RANGE),
            shelf_noise: part(land.shelf_noise, LAND_SHELF_NOISE_RANGE),
            world_km: round(land.world_km.max(1.0)),
            ..land
        };
        let profile = CoastProfile::new(land.radius * land.world_km, texel * land.world_km);
        let deepest = elevation.min.abs().max(elevation.max.abs());
        let reach = profile.reach_km(deepest, 1.0 + WIDE + SHELF_EDGE * land.shelf_noise);
        // The noise has features down to two texels.
        let octaves =
            |size: f64| ((size / (2.0 * texel)).max(1.0).log2().floor() as u32 + 1).min(10);
        Shore {
            land,
            most: land.roughness * BAY_DEPTH * land.radius,
            reach: (reach / land.world_km).min(0.3),
            texel,
            profile,
            octaves: octaves(BAY_SIZE * land.radius),
            shelf_octaves: octaves(SHELF_SIZE * profile.shelf_km / land.world_km),
            elevation,
        }
    }

    /// True if the stroke can change ground at `level`: Add changes only
    /// the sea, and Subtract changes only the land.
    fn takes(&self, level: u16) -> bool {
        self.two_sides() && self.is_land(level) == self.land.subtract
    }

    /// True if the range of the heightmap has land and sea.
    fn two_sides(&self) -> bool {
        (1..=65535).contains(&self.elevation.sea_level())
    }

    fn is_land(&self, level: u16) -> bool {
        u32::from(level) >= self.elevation.sea_level()
    }

    /// The height of the deep sea floor around `p` before the stroke, in
    /// meters.
    fn deep_m(&self, map: &Heightmap, p: V3) -> f64 {
        let plane = Plane::whole(p);
        let (mut sum, mut total) = (DEEP_WEIGHT * DEEP_M, DEEP_WEIGHT);
        for ring in 0..DEEP_RINGS {
            let r = 2f64.powi(ring) * self.profile.shelf_km / self.land.world_km;
            for k in 0..DEEP_PLACES {
                let turn = (k as f64 + 0.5 * f64::from(ring % 2)) * TAU / DEEP_PLACES as f64;
                let at = plane.dir_at(r.min(1.0) * turn.cos(), r.min(1.0) * turn.sin());
                let m = self.elevation.meters(map.sample(at));
                let weight = 0.5f64.powi(ring) * smoothstep(DEEP_FROM_M, DEEP_TO_M, -m);
                sum += weight * m;
                total += weight;
            }
        }
        sum / total
    }

    /// The height of the low hills on a new deep floor, in meters. `cell` is
    /// the width of a cell in radians.
    fn hills_m(&self, p: V3, cell: f64) -> f64 {
        let size = SWELL_KM / self.land.world_km;
        let octaves = (size / (4.0 * cell)).max(1.0).log2() as u32 + 1;
        let mut q = turned(scale(p, 1.0 / size));
        let (mut sum, mut weight) = (0.0, DEEP_SWELL_M);
        for octave in 0..octaves.min(10) {
            sum += weight * noise3x(q, self.land.seed ^ SALT_DEEP ^ octave);
            q = scale(turned(q), 2.0);
            weight *= 0.5;
        }
        sum
    }

    fn bays(&self, p: V3) -> Bays {
        let (r, seed) = (self.land.radius, self.land.seed);
        let at = |size: f64| scale(p, 1.0 / (size * r));
        let stretch = noise3x(at(STRETCH_SIZE), seed ^ SALT_STRETCH);
        let bend = noise3(at(BAY_SIZE), seed ^ SALT_BEND);
        let mut q = turned(add(at(BAY_SIZE), scale(bend, BAY_BEND)));
        let (mut sum, mut total) = (0.0, 0.0);
        let mut weight = 1.0;
        for octave in 0..self.octaves {
            let seed = seed ^ SALT_BAY ^ octave.wrapping_add(1).wrapping_mul(0x6d2b_79f5);
            sum += weight * noise3x(q, seed);
            total += weight;
            q = scale(turned(q), 2.0);
            weight *= GAIN + GAIN_CHANGE * stretch;
        }
        // An inlet follows a bent line where a noise is zero, on some
        // stretches.
        let small = noise3(scale(turned(at(BAY_SIZE)), 5.0), seed ^ SALT_BEND);
        let line = add(at(1.0), add(scale(bend, 0.12), scale(small, 0.05)));
        let line = noise3x(scale(turned(line), 1.0 / INLET_SIZE), seed ^ SALT_INLET);
        let some = noise3x(at(1.3), seed ^ SALT_INLET ^ 1);
        Bays {
            all: ((0.75 + 0.35 * stretch) * 1.6 * sum / total) as f32,
            line: line.abs() as f32,
            wide: (INLET_WIDTH * smoothstep(0.0, 0.6, some)) as f32,
        }
    }

    /// True if a place at the distance `d` to a band is inside the new
    /// shore. `bays` gives the noise of the place.
    fn inside(&self, d: f64, bays: impl FnOnce() -> Bays) -> bool {
        if self.most <= 0.0 || d.abs() >= self.most {
            return d > 0.0;
        }
        let bays = bays();
        let x = d / self.most;
        // An inlet gets narrower inland, and it ends where it is too narrow
        // for the texels.
        let sea = if self.land.subtract { 1.0 } else { -1.0 };
        let wide = f64::from(bays.wide) * (0.7 + sea * x).clamp(0.0, 1.0);
        let inlet = if wide > 0.0 {
            smoothstep(0.5, 2.5, wide * INLET_SIZE * self.land.radius / self.texel)
                * (1.0 - f64::from(bays.line) / wide).max(0.0).sqrt()
        } else {
            0.0
        };
        let by = (f64::from(bays.all) + sea * INLET_DEPTH * inlet).clamp(-1.0, 1.0);
        let by = if by < 0.0 { by * BAY_IN } else { by };
        // The noise fades out where it can move the shore no more.
        d + self.most * (1.0 - x.powi(4)) * by > 0.0
    }

    /// The change of the width and of the depth of the shelf at `p` by its
    /// noise.
    fn uneven(&self, p: V3) -> [f64; 2] {
        let part = self.land.shelf_noise;
        if part <= 0.0 {
            return [0.0; 2];
        }
        let size = SHELF_SIZE * self.profile.shelf_km / self.land.world_km;
        let sum = |salt: u32, gain: f64| {
            let mut q = turned(scale(p, 1.0 / size));
            let (mut sum, mut total, mut weight) = (0.0, 0.0, 1.0);
            for octave in 0..self.shelf_octaves {
                let salt = salt ^ octave.wrapping_add(1).wrapping_mul(0x6d2b_79f5);
                sum += weight * noise3x(q, self.land.seed ^ salt);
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

    /// The level of a texel at `p` that was at `start` before the stroke.
    /// `new` is true inside the new shore, and `at` gives the numbers of the
    /// field there.
    fn level(&self, start: u16, p: V3, new: bool, at: impl Fn(Channel) -> f64) -> u16 {
        let land = &self.land;
        let sea = self.elevation.sea_level();
        let old_m = self.elevation.meters(start);
        let noise =
            |size_km: f64, salt: u32| noise3x(scale(p, land.world_km / size_km), land.seed ^ salt);
        let shelf = || {
            let noise = noise(WIDE_KM, SALT_WIDE) + 0.4 * noise(0.3 * WIDE_KM, SALT_WIDE);
            let [edge, bank] = self.uneven(p);
            Shelf {
                wide: (1.0 + WIDE * noise / 1.4 + edge).max(SHELF_LEAST),
                deep: 1.0 + bank,
            }
        };
        let far = at(if new { Channel::Within } else { Channel::Out });
        let new_m = match (new, land.subtract) {
            (true, false) => {
                let swell = noise(SWELL_KM, SALT_SWELL) + 0.4 * noise(0.4 * SWELL_KM, SALT_SWELL);
                let top = PLAIN_M + SWELL_M * swell;
                if self.is_land(start) {
                    self.profile.joined_m(far, top, old_m, at(Channel::Out))
                } else {
                    self.profile.plain_m(far, top)
                }
            }
            (true, true) => {
                let near = [at(Channel::Out), at(Channel::Edge)];
                let deep = at(Channel::Deep);
                self.profile.cleared_m(far, shelf(), old_m, near, deep)
            }
            (false, false) => self.profile.floor_m(far, shelf(), old_m),
            (false, true) => self.profile.behind_m(far, old_m),
        };
        // A small step of the range can put a low height on the wrong side.
        let level = u32::from(self.elevation.level(new_m));
        let level = if new != land.subtract {
            level.max(sea)
        } else {
            level.min(sea - 1)
        };
        land.limits.apply(f64::from(start), f64::from(level)) as u16
    }
}

/// The numbers of a cell of a field. The distances are in kilometers.
#[derive(Clone, Copy, Debug)]
enum Channel {
    /// Inside the new shore, the distance out of it. The ground that was
    /// on that side before the stroke is inside. Else 0.
    Within,
    /// The distance to the new ground, or 0 on it.
    Out,
    /// For Subtract, the distance out of the paint, or 0 outside the paint.
    Edge,
    /// For Subtract, the height of the deep sea floor, in meters.
    Deep,
}

/// The distances to the new shore on a grid of cells around the pen.
#[derive(Clone, Debug)]
pub struct LandField {
    /// A number that no other field of this process has.
    pub id: u64,
    pub(crate) plane: Plane,
    /// The place of the first cell on the plane, in cells.
    pub(crate) origin: [f64; 2],
    /// The number of cells along each side, and the width of a cell in
    /// radians.
    pub(crate) size: [usize; 2],
    pub(crate) cell: f64,
    /// The largest distance in the cells, and the distance to the shore past
    /// which the cells alone give the side of a texel, in kilometers.
    pub(crate) most_km: f32,
    pub(crate) near_km: f32,
    /// The numbers of `Channel` for each cell, row by row.
    pub(crate) cells: Vec<f32>,
    /// 1 for each block that the plan can change, row by row, and else 0.
    pub(crate) blocks: Vec<f32>,
}

impl LandField {
    /// The numbers of `Channel` at `p`, or `None` in a block that the plan
    /// does not change.
    fn sample(&self, p: V3) -> Option<[f64; CELL_FLOATS]> {
        let (x, y) = self.plane.to_plane(p);
        let place = |v: f64, k: usize| {
            let last = (self.size[k] - 1) as f64 - 1e-3;
            (v / self.cell - self.origin[k]).clamp(0.0, last)
        };
        let (x, y) = (place(x, 0), place(y, 1));
        let (i, j) = (x as usize, y as usize);
        let width = self.size[0];
        if self.blocks[j / BLOCK * (width / BLOCK) + i / BLOCK] == 0.0 {
            return None;
        }
        let (tx, ty) = (x - i as f64, y - j as f64);
        Some(std::array::from_fn(|channel| {
            let at =
                |i: usize, j: usize| f64::from(self.cells[CELL_FLOATS * (j * width + i) + channel]);
            let low = at(i, j) * (1.0 - tx) + at(i + 1, j) * tx;
            let high = at(i, j + 1) * (1.0 - tx) + at(i + 1, j + 1) * tx;
            low * (1.0 - ty) + high * ty
        }))
    }

    /// The direction of the middle of a block.
    fn block_dir(&self, k: usize) -> V3 {
        let across = self.size[0] / BLOCK;
        let at = |axis: usize, block: usize| {
            (self.origin[axis] + (block as f64 + 0.5) * BLOCK as f64) * self.cell
        };
        self.plane.dir_at(at(0, k % across), at(1, k / across))
    }

    /// True if the ground at a place with these numbers does not change: the
    /// new shore is too far away, and the place is not in the paint.
    fn idle(&self, at: [f32; CELL_FLOATS]) -> bool {
        at[Channel::Out as usize] >= IDLE * self.most_km && at[Channel::Edge as usize] <= 0.0
    }
}

/// Some bands of a land stroke, with the distances to the shore after them.
#[derive(Clone, Debug)]
pub struct LandPlan {
    pub(crate) shore: Shore,
    pub(crate) bands: Vec<Band>,
    pub(crate) field: Arc<LandField>,
    pub(crate) face_size: usize,
    pub rects: [Option<TexelRect>; FACES],
}

impl LandPlan {
    /// The new level of a texel at `p`, from its level before the stroke and
    /// its level now.
    fn level(&self, start: u16, now: u16, p: V3) -> u16 {
        let shore = &self.shore;
        let Some(field) = self.field.sample(p) else {
            return now;
        };
        if self.field.idle(field.map(|v| v as f32)) {
            return now;
        }
        let at = |channel| field[channel as usize];
        if !shore.takes(start) {
            // Subtract also takes away the shelf under the paint, and the
            // ground at the old shore adapts to the new one.
            let level = || shore.level(start, p, true, at);
            return match (shore.two_sides(), shore.land.subtract) {
                (false, _) => now,
                (true, true) => level().min(now),
                (true, false) => level().max(now),
            };
        }
        let mut bays = None;
        let near_km = f64::from(self.field.near_km);
        // Far from the shore, the cells give the side.
        let new = !shore.takes(now)
            || at(Channel::Within) > near_km
            || (at(Channel::Out) <= near_km
                && self.bands.iter().any(|band| {
                    shore.inside(band.distance(p), || {
                        *bays.get_or_insert_with(|| shore.bays(p))
                    })
                }));
        let level = shore.level(start, p, new, at);
        if shore.land.subtract {
            level.min(now)
        } else {
            level.max(now)
        }
    }
}

/// The cells of a tile of the grid.
#[derive(Clone, Debug)]
struct Tile {
    /// The number of bands of the stroke that the cells hold.
    bands: usize,
    /// The stroke can turn the cell into land, or into sea.
    old: Vec<bool>,
    /// The cell is inside the new shore. With Subtract, a cell that was sea
    /// is here if it is in the paint.
    new: Vec<bool>,
    /// The noise of each cell that needed it.
    bays: Vec<Option<Bays>>,
    /// The deep floor of each cell in meters. It is empty for Add.
    deep: Vec<f32>,
    /// The numbers of each cell in the last plan that could change it, or not
    /// a number.
    sent: Vec<[f32; CELL_FLOATS]>,
    /// The paint covers the block, and the noise does not move the shore into
    /// it.
    full: [bool; TILE_BLOCKS * TILE_BLOCKS],
}

/// One land stroke.
#[derive(Debug)]
pub struct LandStroke {
    shore: Shore,
    face_size: usize,
    bands: Vec<Band>,
    last: Option<(V3, f64)>,
    plane: Option<Plane>,
    tiles: HashMap<(i32, i32), Tile>,
}

impl LandStroke {
    /// Starts a stroke on a heightmap with `face_size` texels along one side
    /// of a face.
    pub fn new(land: Land, face_size: usize, elevation: Elevation) -> LandStroke {
        LandStroke {
            shore: Shore::new(land, face_size, elevation),
            face_size,
            bands: Vec::new(),
            last: None,
            plane: None,
            tiles: HashMap::new(),
        }
    }

    /// Adds places of the pen to the stroke, and returns the plans that
    /// change the ground. The flow of a place is the half-width of the paint
    /// there, as a part of the brush radius. A place that is not
    /// joined starts a new line. `map` holds the ground from before the stroke.
    pub fn step(&mut self, map: &Heightmap, places: &[PenPlace]) -> Vec<LandPlan> {
        let mut plans = Vec::new();
        let mut group: Vec<Band> = Vec::new();
        for place in places {
            let to = (
                normalize(place.center),
                place.flow.clamp(0.0, 1.0) * place.radius.min(crate::MAX_BRUSH_RADIUS),
            );
            let from = self.last.filter(|_| place.joined).unwrap_or(to);
            self.last = Some(to);
            let band = Band::new(from, to);
            let away =
                (self.plane).is_none_or(|plane| angle(plane.center, band.center) > PLANE_REACH);
            group.push(band);
            // One large field takes less time than two small ones.
            let full = group.len() > PLAN_BANDS
                || (self.plane).is_some_and(|plane| {
                    let [across, down] = self.window(plane, &group).1;
                    across * down > FIELD_TILES
                });
            group.pop();
            if !group.is_empty() && (full || away) {
                plans.extend(self.plan(map, std::mem::take(&mut group)));
            }
            if away {
                self.plane = Some(Plane::whole(band.center));
                self.tiles.clear();
            }
            group.push(band);
        }
        if !group.is_empty() {
            plans.extend(self.plan(map, group));
        }
        plans
    }

    /// The distance past the shore of a band where the field can change, in
    /// radians.
    fn more(&self) -> f64 {
        let shore = &self.shore;
        shore.reach + (2.0 * self.round()).max(2.0 * SMOOTH as f64 * shore.texel)
    }

    /// The distance over which the lines of equal distance get round, in
    /// radians.
    fn round(&self) -> f64 {
        ROUND * self.shore.profile.shelf_km / self.shore.land.world_km
    }

    /// The width of a cell, in radians. It is the same in the whole stroke.
    fn cell(&self) -> f64 {
        let shore = &self.shore;
        let widest = WINDOW_RADII * shore.land.radius + shore.most + 2.0 * self.more();
        (2.0 * widest / WINDOW_CELLS).max(shore.texel)
    }

    /// The first tile of the grid around some bands, and the number of tiles
    /// along each side.
    fn window(&self, plane: Plane, bands: &[Band]) -> ([i32; 2], [usize; 2]) {
        let cell = self.cell();
        let more = self.shore.most + 2.0 * self.more() + cell * BLOCK as f64;
        let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
        for band in bands {
            let (x, y) = plane.to_plane(band.center);
            // The plane makes distances across the radius longer.
            let far = (x.hypot(y) + band.circle() + more).min(2.0);
            let reach = (band.circle() + more) * far / far.sin();
            for (k, v) in [x, y].into_iter().enumerate() {
                low[k] = low[k].min(v - reach);
                high[k] = high[k].max(v + reach);
            }
        }
        let side = cell * TILE as f64;
        let tile = |v: f64| (v / side).floor() as i32;
        let mut first = low.map(tile);
        let mut count = [0, 1].map(|k| (tile(high[k]) - first[k] + 1) as usize);
        if bands.len() == 1 {
            // The grid of one band always fits in a field.
            for k in 0..2 {
                let over = count[k].saturating_sub(FIELD_SIDE);
                first[k] += (over / 2) as i32;
                count[k] -= over;
            }
        }
        (first, count)
    }

    /// The plan of some bands, or `None` if they change nothing.
    fn plan(&mut self, map: &Heightmap, bands: Vec<Band>) -> Option<LandPlan> {
        let shore = self.shore;
        let plane = self.plane.expect("the stroke has a plane");
        self.bands.extend_from_slice(&bands);
        let cell = self.cell();
        let (first, count) = self.window(plane, &bands);
        let keys: Vec<(i32, i32)> = (0..count[0] * count[1])
            .map(|k| {
                let (x, y) = (k % count[0], k / count[0]);
                (first[0] + x as i32, first[1] + y as i32)
            })
            .collect();
        let (tiles, all) = (&self.tiles, &self.bands);
        let work =
            |k: usize| Tile::grown(tiles.get(&keys[k]), keys[k], cell, plane, all, &shore, map);
        let grown = par::tasks(keys.len(), work);
        for (key, tile) in keys.iter().zip(grown) {
            if let Some(tile) = tile {
                self.tiles.insert(*key, tile);
            }
        }
        let size = count.map(|n| n * TILE);
        let mut field = LandField {
            id: FIELD_IDS.fetch_add(1, Ordering::Relaxed),
            plane,
            origin: first.map(|t| f64::from(t) * TILE as f64),
            size,
            cell,
            most_km: (shore.reach * shore.land.world_km) as f32,
            near_km: (NEAR * cell * shore.land.world_km) as f32,
            cells: self.distances(&keys, size, cell),
            blocks: Vec::new(),
        };
        let blocks = self.changed_blocks(&keys, &field, &bands);
        let near = cell * BLOCK as f64 * BLOCK_CIRCLE + shore.texel;
        let n = self.face_size;
        let live: Vec<usize> = (0..blocks.len()).filter(|&k| blocks[k]).collect();
        let rects = std::array::from_fn(|face| {
            let rects = par::cells(live.len(), |k| {
                brush_rect(n, face, field.block_dir(live[k]), near)
            });
            rects.into_iter().flatten().reduce(|a, b| TexelRect {
                x0: a.x0.min(b.x0),
                y0: a.y0.min(b.y0),
                x1: a.x1.max(b.x1),
                y1: a.y1.max(b.y1),
            })
        });
        field.blocks = blocks.into_iter().map(|b| f32::from(u8::from(b))).collect();
        (!live.is_empty()).then(|| LandPlan {
            shore,
            bands,
            field: Arc::new(field),
            face_size: self.face_size,
            rects,
        })
    }

    /// The blocks of a field where `bands` can change the ground: the
    /// numbers of the field are not those of the plan before, or a band
    /// moves the shore between the cells.
    fn changed_blocks(
        &mut self,
        keys: &[(i32, i32)],
        field: &LandField,
        bands: &[Band],
    ) -> Vec<bool> {
        let shore = self.shore;
        let more = shore.most + self.more();
        let [width, height] = field.size;
        let (across, down) = (width / BLOCK, height / BLOCK);
        let circle = field.cell * BLOCK as f64 * BLOCK_CIRCLE;
        // For each block: the bands can change it, the shore can be in it,
        // and it is all inside the shore.
        let states = par::cells(across * down, |k| {
            let p = field.block_dir(k);
            let reached =
                (bands.iter()).any(|band| angle(band.center, p) < band.circle() + more + circle);
            if !reached {
                return [false; 3];
            }
            let d = bands.iter().map(|b| b.distance(p)).fold(f64::MIN, f64::max);
            [true, d > -shore.most - circle, d > shore.most + circle]
        });
        let columns = width / TILE;
        let mut blocks = vec![false; across * down];
        for (t, key) in keys.iter().enumerate() {
            let tile = self.tiles.get_mut(key).expect("the tile has its cells");
            let (tx, ty) = (t % columns * TILE, t / columns * TILE);
            for b in 0..TILE_BLOCKS * TILE_BLOCKS {
                let (bx, by) = (b % TILE_BLOCKS * BLOCK, b / TILE_BLOCKS * BLOCK);
                let block = (ty + by) / BLOCK * across + (tx + bx) / BLOCK;
                let [reached, touched, full] = states[block];
                if !reached {
                    continue;
                }
                let mut near = false;
                for c in 0..BLOCK * BLOCK {
                    let (x, y) = (bx + c % BLOCK, by + c / BLOCK);
                    let from = CELL_FLOATS * ((ty + y) * width + tx + x);
                    let now: [f32; CELL_FLOATS] = std::array::from_fn(|i| field.cells[from + i]);
                    let sent = &mut tile.sent[y * TILE + x];
                    near |= now[0].max(now[1]) < field.near_km + field.near_km / NEAR as f32;
                    if *sent != now && !field.idle(now) {
                        // The places before a cell also read it.
                        let (x, y) = (tx + x, ty + y);
                        for (x, y) in [(1, 1), (0, 1), (1, 0), (0, 0)]
                            .map(|(i, j)| (x.max(i) - i, y.max(j) - j))
                        {
                            blocks[y / BLOCK * across + x / BLOCK] = true;
                        }
                    }
                    *sent = now;
                }
                blocks[block] |= touched && near && !tile.full[b];
                tile.full[b] |= full;
            }
        }
        for (block, [reached, ..]) in blocks.iter_mut().zip(states) {
            *block &= reached;
        }
        blocks
    }

    /// The cells of a field on the tiles of `keys`, with `width` and
    /// `height` cells.
    fn distances(&self, keys: &[(i32, i32)], [width, height]: [usize; 2], cell: f64) -> Vec<f32> {
        let count = width * height;
        let shore = &self.shore;
        let tiles: Vec<&Tile> = keys.iter().map(|key| &self.tiles[key]).collect();
        let at = |k: usize| {
            let (i, j) = (k % width, k / width);
            (
                tiles[j / TILE * (width / TILE) + i / TILE],
                j % TILE * TILE + i % TILE,
            )
        };
        let new = par::cells(count, |k| {
            let (tile, c) = at(k);
            tile.old[c] && tile.new[c]
        });
        // The ground on the new side of the shore, with the ground that was
        // there before.
        let whole = par::cells(count, |k| {
            let (tile, c) = at(k);
            !tile.old[c] || tile.new[c]
        });
        // The means of round numbers are the same in each window.
        let round = |v: f64| (v * 1048576.0).round() / 1048576.0;
        let most = round(shore.reach / cell);
        let reach = (self.round() / cell) as usize;
        let side = |cells: &[bool], inside: bool| {
            let far = squared_to(cells, !inside, width, height);
            // The shore is halfway between two cells.
            let far = par::cells(count, |k| round((far[k].sqrt() - 1.0).clamp(0.0, most)));
            let mean = |v: &[f64], reach: usize| {
                let once =
                    |v: &[f64], width: usize| transposed(&box_mean(v, width, reach, round), width);
                once(&once(v, width), height)
            };
            // The small mean removes the steps of the cells, and the large
            // one rounds the creases.
            let fine = mean(&mean(&far, SMOOTH), SMOOTH);
            let round = mean(&far, reach.max(SMOOTH));
            par::cells(count, |k| fine[k].min(round[k]))
        };
        let subtract = shore.land.subtract;
        // One thread makes each field, because the starts of more threads
        // take longer than the work.
        let mut sides = par::alone(2 + usize::from(subtract), |k| match k {
            0 => side(&whole, true),
            1 => side(&new, false),
            _ => {
                let paint: Vec<bool> = (0..count)
                    .map(|k| {
                        let (tile, c) = at(k);
                        tile.new[c]
                    })
                    .collect();
                side(&paint, true)
            }
        })
        .into_iter();
        let mut next = || sides.next().unwrap_or_default();
        let (within, out, edge) = (next(), next(), next());
        let km = cell * shore.land.world_km;
        let mut cells = vec![0.0; CELL_FLOATS * count];
        par::fill(&mut cells, |k| {
            let (cell, channel) = (k / CELL_FLOATS, k % CELL_FLOATS);
            match channel {
                0 => (within[cell] * km) as f32,
                1 => (out[cell] * km) as f32,
                2 if subtract => (edge[cell] * km) as f32,
                3 if subtract => {
                    let (tile, c) = at(cell);
                    tile.deep[c]
                }
                _ => 0.0,
            }
        });
        cells
    }
}

impl Tile {
    /// The tile with all bands of the stroke, or `None` if `tile` has them.
    fn grown(
        tile: Option<&Tile>,
        key: (i32, i32),
        cell: f64,
        plane: Plane,
        bands: &[Band],
        shore: &Shore,
        map: &Heightmap,
    ) -> Option<Tile> {
        if tile.is_some_and(|tile| tile.bands == bands.len()) {
            return None;
        }
        let dir = |c: usize| {
            let x = f64::from(key.0) * TILE as f64 + (c % TILE) as f64;
            let y = f64::from(key.1) * TILE as f64 + (c / TILE) as f64;
            plane.dir_at(x * cell, y * cell)
        };
        let mut tile = tile.cloned().unwrap_or_else(|| Tile {
            bands: 0,
            old: (0..TILE * TILE)
                .map(|c| shore.takes(map.sample(dir(c))))
                .collect(),
            new: vec![false; TILE * TILE],
            bays: vec![None; TILE * TILE],
            deep: if shore.land.subtract {
                let height = |x: i32, y: i32| {
                    let at = |tile: i32, k: i32| {
                        f64::from(tile) * TILE as f64 + f64::from(k) * DEEP_STEP as f64
                    };
                    let (x, y) = (at(key.0, x), at(key.1, y));
                    shore.deep_m(map, plane.dir_at(x * cell, y * cell))
                };
                let floor = deep_floor(height).into_iter().enumerate();
                floor
                    .map(|(c, m)| m + shore.hills_m(dir(c), cell) as f32)
                    .collect()
            } else {
                Vec::new()
            },
            sent: vec![[f32::NAN; CELL_FLOATS]; TILE * TILE],
            full: [false; TILE_BLOCKS * TILE_BLOCKS],
        });
        let middle = dir(TILE * TILE / 2 + TILE / 2);
        let corner = cell * TILE as f64;
        let near = bands[tile.bands..]
            .iter()
            .filter(|band| angle(band.center, middle) < band.circle() + shore.most + corner);
        let near: Vec<&Band> = near.collect();
        tile.bands = bands.len();
        if near.is_empty() {
            return Some(tile);
        }
        for c in 0..TILE * TILE {
            if tile.new[c] || !(tile.old[c] || shore.land.subtract) {
                continue;
            }
            let p = dir(c);
            if !tile.old[c] {
                tile.new[c] = shore.two_sides() && near.iter().any(|b| b.distance(p) > 0.0);
                continue;
            }
            let bays = &mut tile.bays[c];
            tile.new[c] = near.iter().any(|band| {
                shore.inside(band.distance(p), || {
                    *bays.get_or_insert_with(|| shore.bays(p))
                })
            });
        }
        Some(tile)
    }
}

/// The deep floor of the cells of a tile, from its height at each
/// `DEEP_STEP`th cell. `height` gets the number of a place, from 1 step
/// before the tile. The cells follow a smooth surface near the places, with
/// no creases.
fn deep_floor(height: impl Fn(i32, i32) -> f64) -> Vec<f32> {
    let side = TILE / DEEP_STEP + 3;
    let places: Vec<f64> = (0..side * side)
        .map(|k| height((k % side) as i32 - 1, (k / side) as i32 - 1))
        .collect();
    // The weights of 4 places in a row, of a cubic B-spline.
    let weights = |v: usize| {
        let t = (v % DEEP_STEP) as f64 / DEEP_STEP as f64;
        let (t2, t3) = (t * t, t * t * t);
        [
            (1.0 - 3.0 * t + 3.0 * t2 - t3) / 6.0,
            (4.0 - 6.0 * t2 + 3.0 * t3) / 6.0,
            (1.0 + 3.0 * t + 3.0 * t2 - 3.0 * t3) / 6.0,
            t3 / 6.0,
        ]
    };
    let cell = |c: usize| {
        let (x, y) = (c % TILE, c / TILE);
        let first = y / DEEP_STEP * side + x / DEEP_STEP;
        let (wx, wy) = (weights(x), weights(y));
        let places = (0..16).map(|k| wx[k % 4] * wy[k / 4] * places[first + k / 4 * side + k % 4]);
        places.sum::<f64>() as f32
    };
    (0..TILE * TILE).map(cell).collect()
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
/// `round` changes each mean.
fn box_mean(v: &[f64], width: usize, reach: usize, round: impl Fn(f64) -> f64 + Sync) -> Vec<f64> {
    let mut out = vec![0.0; v.len()];
    par::rows(&mut out, width, |j, row| {
        let v = &v[j * width..][..width];
        let at = |i: i64| v[i.clamp(0, width as i64 - 1) as usize];
        let reach = reach as i64;
        let mut sum: f64 = (-reach..=reach).map(at).sum();
        for (i, out) in (0..).zip(row) {
            *out = round(sum / (2 * reach + 1) as f64);
            sum += at(i + reach + 1) - at(i - reach);
        }
    });
    out
}

impl Heightmap {
    /// Applies a plan of a land stroke. Call this in a stroke. Returns the
    /// number of texels that changed.
    pub fn land(&mut self, plan: &LandPlan) -> usize {
        let n = self.face_size();
        assert_eq!(plan.face_size, n, "the face size of the plan");
        let mut changed = 0;
        for (face, rect) in plan.rects.into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            let width = rect.x1 - rect.x0;
            let map = &*self;
            let texels = par::cells(width * (rect.y1 - rect.y0), |k| {
                let (x, y) = (rect.x0 + k % width, rect.y0 + k / width);
                let now = map.texel(face, x, y);
                let start = map.level_before(face, x, y);
                (now, plan.level(start, now, map.texel_dir(face, x, y)))
            });
            for (k, (now, new)) in texels.into_iter().enumerate() {
                if new != now {
                    self.set(face, rect.x0 + k % width, rect.y0 + k / width, new);
                    changed += 1;
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cube::FACES;
    use crate::math::lonlat_to_dir;

    const KM: f64 = 6371.0;
    const N: usize = 256;

    /// The points of a bent stroke over an edge of a face, about `size`
    /// degrees long.
    fn path(size: f64) -> Vec<V3> {
        (0..=20)
            .map(|k| {
                let t = f64::from(k) / 20.0 - 0.5;
                lonlat_to_dir(45.0 + size * t, 5.0 + 0.3 * size * (5.0 * t).sin())
            })
            .collect()
    }

    /// A stroke along `points`, in steps of `step` places. The pressure
    /// changes the width from `from` to 1.
    fn stroke(points: &[V3], from: f64, step: usize, land: Land, before: &Heightmap) -> Heightmap {
        let share = |k: usize| from + (1.0 - from) * k as f64 / (points.len() - 1) as f64;
        let places: Vec<PenPlace> = (0..points.len())
            .map(|k| PenPlace {
                center: points[k],
                radius: land.radius,
                hardness: 1.0,
                flow: share(k),
                joined: k > 0,
            })
            .collect();
        let mut stroke = LandStroke::new(land, before.face_size(), before.elevation());
        let mut map = before.snapshot();
        map.begin_stroke();
        for places in places.chunks(step) {
            for plan in stroke.step(before, places) {
                map.land(&plan);
            }
        }
        map.end_stroke();
        map
    }

    fn settings(subtract: bool, roughness: f64) -> Land {
        Land {
            subtract,
            radius: 300.0 / KM,
            roughness,
            shelf_noise: LAND_SHELF_NOISE,
            seed: 3,
            world_km: KM,
            limits: Limits::default(),
        }
    }

    /// Sea and land under the stroke, with heights from -4,000 to 2,000 m.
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

    fn lay(size: f64, land: Land, before: &Heightmap) -> Heightmap {
        stroke(&path(size), 1.0, 4, land, before)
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

    /// The distance of `p` to the edge of the band of a stroke, positive
    /// inside, from many circles along the path.
    fn signed(points: &[V3], from: f64, radius: f64, p: V3) -> f64 {
        let parts = 12;
        let last = points.len() - 1;
        let circles = (0..=last * parts).map(|i| {
            let (k, t) = (i / parts, (i % parts) as f64 / parts as f64);
            let next = points[(k + 1).min(last)];
            let q = normalize(add(scale(points[k], 1.0 - t), scale(next, t)));
            let share = from + (1.0 - from) * i as f64 / (last * parts) as f64;
            radius * share - angle(q, p)
        });
        circles.fold(f64::MIN, f64::max)
    }

    #[test]
    fn a_smooth_shore_follows_the_edge_of_the_band_across_a_face_edge() {
        let texel = FRAC_PI_2 / N as f64;
        let sea = Elevation::default().sea_level();
        for (subtract, m) in [(false, -4000.0), (true, 900.0)] {
            for (size, from, radius) in [(12.0, 1.0, 0.05), (30.0, 0.4, 0.1), (40.0, 1.0, 0.3)] {
                let before = flat(m);
                let points = path(size);
                let land = Land {
                    radius,
                    ..settings(subtract, 0.0)
                };
                let after = stroke(&points, from, 4, land, &before);
                let mut new = 0;
                for (p, _, level) in texels(&before, &after) {
                    if angle(p, points[10]) > 1.0 {
                        assert!((level >= sea) == subtract);
                        continue;
                    }
                    let d = signed(&points, from, radius, p);
                    if d.abs() < 0.1 * texel {
                        continue;
                    }
                    assert_eq!((level >= sea) != subtract, d > 0.0, "{size} {}", d / texel);
                    new += usize::from(d > 0.0);
                }
                assert!(new > 100);
            }
        }
    }

    #[test]
    fn subtract_takes_away_land_with_its_shelf() {
        let e = Elevation::default();
        let before = flat(-4000.0);
        let island = lay(8.0, settings(false, 0.5), &before);
        let points = path(14.0);
        let land = Land {
            radius: 800.0 / KM,
            ..settings(true, 0.0)
        };
        let after = stroke(&points, 1.0, 4, land, &island);
        let mut deep = 0;
        for ((p, old, new), (_, _, first)) in texels(&island, &after)
            .into_iter()
            .zip(texels(&island, &before))
        {
            if signed(&points, 1.0, 450.0 / KM, p) > 0.0 && old != first {
                assert!(e.meters(new as u16) < -3000.0);
                deep += 1;
            }
            // The sea floor outside the paint does not change.
            if signed(&points, 1.0, land.radius, p) < -200.0 / KM {
                assert_eq!(old, new);
            }
        }
        assert!(deep > 50);
    }

    #[test]
    fn add_only_raises_the_land_and_subtract_only_lowers_the_sea() {
        let before = mixed();
        let sea = before.elevation().sea_level();
        for roughness in [0.0, 0.8] {
            for subtract in [false, true] {
                let after = lay(20.0, settings(subtract, roughness), &before);
                let mut turned = 0;
                for (_, old, new) in texels(&before, &after) {
                    if (old >= sea) != subtract {
                        // The ground can only move away from the shore.
                        assert!(if subtract { new <= old } else { new >= old });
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
        let points = path(12.0);
        for subtract in [false, true] {
            let after = lay(12.0, settings(subtract, 1.0), &before);
            for (p, old, new) in texels(&before, &after) {
                if signed(&points, 1.0, 300.0 / KM, p) < -1100.0 / KM {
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
                let land = Land {
                    shelf_noise,
                    seed,
                    ..settings(subtract, 0.0)
                };
                let texels = texels(&before, &lay(12.0, land, &before));
                texels.iter().map(|t| t.2).collect::<Vec<u32>>()
            };
            let (smooth, one, two) = (shelf(3, 0.0), shelf(3, 1.0), shelf(4, 1.0));
            assert!(smooth != one && one != two);
            for (a, b) in smooth.iter().zip(&one) {
                assert!((*a >= sea) == (*b >= sea));
            }
        }
    }

    #[test]
    fn roughness_moves_the_shore_by_the_seed_and_keeps_the_middle_of_the_band() {
        let sea = Elevation::default().sea_level();
        for subtract in [false, true] {
            let before = flat(if subtract { 900.0 } else { -4000.0 });
            let rough = |seed: u32, roughness: f64| {
                let land = Land {
                    seed,
                    ..settings(subtract, roughness)
                };
                let after = lay(12.0, land, &before);
                for p in path(12.0) {
                    assert!((u32::from(after.sample(p)) >= sea) != subtract);
                }
                let texels = texels(&before, &after);
                texels.iter().map(|t| t.2 >= sea).collect::<Vec<bool>>()
            };
            let (smooth, one, two) = (rough(3, 0.0), rough(3, 1.0), rough(4, 1.0));
            assert!(smooth != one && one != two);
        }
    }

    #[test]
    fn the_steps_have_no_effect_and_a_stroke_is_one_undo_step() {
        let before = mixed();
        for subtract in [false, true] {
            let land = settings(subtract, 0.7);
            // The path crosses itself, and it is longer than one plane.
            let mut points = path(50.0);
            points.extend((0..=10).map(|k| lonlat_to_dir(60.0 - 3.0 * f64::from(k), 3.0)));
            let mut one = stroke(&points, 0.5, 1, land, &before);
            let two = stroke(&points, 0.5, points.len(), land, &before);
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
            let land = Land {
                limits,
                ..settings(subtract, 0.0)
            };
            for (_, old, new) in texels(&before, &lay(20.0, land, &before)) {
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
                let after = lay(12.0, settings(subtract, 0.0), &before);
                assert!(texels(&before, &after).iter().all(|t| t.1 == t.2));
            }
        }
    }
}
