//! The tilt brush.
//!
//! The user paints an area. The brush lays tilted layers of rock in it, or it
//! tilts the layers that are there. It raises the ground and erodes it, so
//! the edges of the hard layers stay as ridges with one steep side.

use std::sync::Arc;

use crate::area::{AreaGrid, Plane};
use crate::basin::fractal;
use crate::cube::FACES;
use crate::erode::{ErodeBrush, Erosion, ParticleBrush};
use crate::flow::{Window, WindowHeights};
use crate::heightmap::{Heightmap, Limits, TILE_SIZE, TexelRect, noise3};
use crate::line::smoothstep;
use crate::margin::circle_window_of;
use crate::math::{V3, scale};
use crate::par;
use crate::particles::{ParticleSettings, RunWater};
use crate::rock::{Bed, RockMap, TiltPlace, texel_dir};

/// The range of the angle of the layers in degrees, and its default.
pub const TILT_ANGLE_RANGE: (f64, f64) = (0.05, 1.0);
pub const TILT_ANGLE: f64 = 0.18;
/// The default direction in which the layers go down, in degrees clockwise
/// from north.
pub const TILT_DIRECTION: f64 = 270.0;
/// The range of the rise of the ground in meters, and its default.
pub const TILT_HEIGHT_RANGE: (f64, f64) = (0.0, 1000.0);
pub const TILT_HEIGHT_M: f64 = 350.0;
/// The default strength of the erosion.
pub const TILT_EROSION: f64 = 0.5;

/// The size of the shapes of the layers on the ground, in kilometers, and its
/// largest angle in radians.
const SIZE_KM: f64 = 460.0;
const MOST_SIZE: f64 = 0.3;

/// The angle of the layers goes up and down by this part along the area.
const CHANGE: f64 = 0.43;

/// The ground gets its full rise at this part of the size from the edge of the
/// area, or at `NARROW` of the way to the middle of a narrow area.
const RAMP: f64 = 0.3;
const NARROW: f64 = 0.8;
/// Ground above sea level gets the full rise from this height, in meters.
const COAST_M: f64 = 40.0;

/// The rise gets smaller by this part of the height along the area, in the
/// direction in which the layers go down.
const SLOPE: f64 = 0.8;

/// The ground that rises gets hollows of this mean depth, as a part of the
/// height, and of this size in kilometers. They give the rivers their paths.
const ROUGH: f64 = 0.23;
const ROUGH_KM: f64 = 60.0;

/// The largest brush of the erosion, as a part of the size. Smaller brushes
/// fill the narrow parts of the area.
const BRUSH: f64 = 0.22;
/// A brush has its center at least this part of its radius inside the area.
const INSET: f64 = 0.4;
/// The distance between two brushes, as a part of their radius.
const BRUSH_STEP: f64 = 0.3;

/// The number of erosion steps, for a full build and for a draft.
const STEPS: [usize; 2] = [16, 4];
/// The strength of all the steps at an erosion of 1.
const EROSION: f64 = 128.0;
const BRANCHING: f64 = 0.5;
/// The most cells along one side of the erosion.
const CELLS: usize = 1024;
/// The erosion with particles starts with this part of the strength without
/// them. It cuts the first streams, because smooth ground has none.
const FIRST: f64 = 0.6;
/// The number of the first steps, for a full build and for a draft.
const FIRST_STEPS: [usize; 2] = [8, 4];
/// The time that the particles run at an erosion of 1, and the number of
/// their steps, for a full build and for a draft.
const PARTICLE_MYR: f64 = 8.0;
const PARTICLE_STEPS: [usize; 2] = [40, 16];
/// The lowest slope of the valleys, as a part of the slope before the
/// erosion.
const PARTICLE_EASE: f32 = 0.2;
/// The most and the fewest cells along one side of the erosion with
/// particles, and the size of a cell in kilometers. A larger area has larger
/// cells.
const PARTICLE_CELLS: usize = 768;
const PARTICLE_LEAST_CELLS: usize = 128;
const PARTICLE_CELL_KM: f64 = 1.6;
const MOST_NODES: f64 = 1_000_000.0;

/// The least and the largest thickness of a layer in meters, and its softest
/// and hardest rock.
const HARD: [(f64, f64); 2] = [(60.0, 380.0), (0.75, 1.0)];
const SOFT: [(f64, f64); 2] = [(110.0, 480.0), (0.05, 0.3)];
/// A soft layer is a stack of thinner ones with about this thickness in meters.
/// Their hardness differs from that of the layer by at most `PART_HARDNESS`.
const PART_M: f64 = 70.0;
const PART_HARDNESS: f64 = 0.1;

/// The waves in the bottom of a layer: their size as a part of the size of the
/// shapes, and their height in meters. Two layers with the third number between
/// them in meters have different waves, so the ridges are not parallel. The
/// small waves make the edge of a hard layer ragged. The last number is a salt.
const WAVES: [(f64, f64, f64, u32); 3] = [
    (0.45, 150.0, 1000.0, 53),
    (0.11, 80.0, 150.0, 61),
    (0.045, 35.0, 150.0, 67),
];
/// The waves move a bottom by less than this, in meters.
const WAVES_M: f64 = 312.0;
/// A hard layer has its full thickness where a noise is above the second
/// number, and it ends where the noise is below the first one. The noise has
/// features of `THIN_SIZE` times the size of the shapes.
const THIN: (f64, f64) = (-0.7, -0.1);
const THIN_SIZE: f64 = 0.35;

/// The settings of the tilt brush.
#[derive(Clone, Debug, PartialEq)]
pub struct TiltArea {
    /// The rings of the painted area, by the even-odd rule.
    pub rings: Vec<Vec<V3>>,
    /// The first point of the paint. The layers keep their places while the
    /// area grows.
    pub anchor: V3,
    /// The angle of the layers to the horizontal, in degrees.
    pub angle: f64,
    /// The direction in which the layers go down, in degrees clockwise from
    /// north.
    pub direction: f64,
    /// The rise of the ground before the erosion, in meters. The side where
    /// the layers come up gets all of it.
    pub height_m: f64,
    /// The strength of the erosion, from 0 to 1. With no erosion and no rise,
    /// only the rock changes.
    pub erosion: f64,
    /// The rivers of the erosion with particles of water. The brush sets
    /// `time` and `ease`. `None`: the erosion has no particles.
    pub particles: Option<ParticleSettings>,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    pub seed: u32,
    pub limits: Limits,
    /// A quick form of the erosion, for a build while the pen paints.
    pub draft: bool,
}

/// The tilted layers of an area, and the ground above them.
pub struct Tilt {
    area: TiltArea,
    grid: AreaGrid,
    /// The size of the shapes of the layers, in radians.
    size: f64,
    /// The distance from the edge to the full rise, in radians.
    ramp: f64,
    /// The first and the last place of the area down the tilt, in radians.
    along: (f64, f64),
    beds: Vec<Bed>,
    /// The levels of the ground after the change.
    levels: Vec<(usize, TexelRect, Vec<u16>)>,
    rock: Option<RockMap>,
}

/// A number from 0 to 1.
fn random(seed: u32, k: u32) -> f64 {
    let mut h = (u64::from(seed) << 32 | u64::from(k)).wrapping_add(0x9e37_79b9_7f4a_7c15);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

impl Tilt {
    /// Builds the change of an area. `map` holds the ground and the rock from
    /// before the stroke.
    pub fn new(area: TiltArea, map: &Heightmap) -> Tilt {
        Tilt::new_until(area, map, None, &|| false).expect("the build does not stop")
    }

    /// The same as `new`. A build that `stop` ends is `None`. `water` runs the
    /// particles. Without it, the CPU runs them, and the ground is equal.
    pub fn new_until(
        area: TiltArea,
        map: &Heightmap,
        water: Option<Arc<dyn RunWater>>,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<Tilt> {
        let area = TiltArea {
            angle: area.angle.clamp(TILT_ANGLE_RANGE.0, TILT_ANGLE_RANGE.1),
            height_m: area
                .height_m
                .clamp(TILT_HEIGHT_RANGE.0, TILT_HEIGHT_RANGE.1),
            erosion: area.erosion.clamp(0.0, 1.0),
            world_km: area.world_km.max(1.0),
            ..area
        };
        let size = (SIZE_KM / area.world_km).min(MOST_SIZE);
        let texel = std::f64::consts::FRAC_PI_2 / map.face_size() as f64;
        let pad = 0.05 * size + 4.0 * texel;
        let grid = AreaGrid::new(
            Plane::new(area.anchor),
            &area.rings,
            pad,
            |[x0, y0, x1, y1]| {
                let nodes = (x1 - x0 + 2.0 * pad) * (y1 - y0 + 2.0 * pad);
                (nodes / MOST_NODES).sqrt().max(texel)
            },
        );
        let deep = grid.signed.iter().copied().fold(0.0, f64::max);
        let mut tilt = Tilt {
            ramp: (RAMP * size).min(NARROW * deep).max(texel),
            size,
            area,
            grid,
            along: (0.0, 0.0),
            beds: Vec::new(),
            levels: Vec::new(),
            rock: None,
        };
        let places = (tilt.area.rings.iter().flatten()).map(|&p| tilt.down(p));
        tilt.along = places.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), d| {
            (a.min(d), b.max(d))
        });
        tilt.beds = tilt.lay_beds();
        tilt.build(map, water, stop)?;
        Some(tilt)
    }

    /// The settings, inside their limits.
    pub fn area(&self) -> &TiltArea {
        &self.area
    }

    /// The rock after the change. `None`: the ground has no rock layers.
    pub fn rock(&self) -> Option<&RockMap> {
        self.rock.as_ref()
    }

    /// The rectangles of the texels that the change can reach.
    pub fn rects(&self) -> [Option<TexelRect>; FACES] {
        let mut rects: [Option<TexelRect>; FACES] = [None; FACES];
        for &(face, rect, _) in &self.levels {
            rects[face] = Some(rects[face].map_or(rect, |r| r.union(rect)));
        }
        rects
    }

    fn build(
        &mut self,
        map: &Heightmap,
        water: Option<Arc<dyn RunWater>>,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<()> {
        let n = map.face_size();
        let mut work = map.snapshot();
        let mut rects = self.grid.rects(map);
        if self.area.height_m > 0.0 {
            for (face, rect) in rects.iter().enumerate() {
                let Some(rect) = *rect else { continue };
                let levels = self.raised(map, face, rect);
                work.store_rect(face, rect, &levels);
            }
        }
        let circles = if self.area.erosion > 0.0 {
            self.circles()
        } else {
            Vec::new()
        };
        if !circles.is_empty() {
            let plain;
            let old = match map.rock() {
                Some(rock) => rock,
                None => {
                    plain = RockMap::new(n, 1);
                    &plain
                }
            };
            let rock = self.tilted(old, map, &work, &tiles_of(&rects));
            let window = self.window(&circles, n);
            let mut erosion = Erosion::window_alone(&WindowHeights::new(&work, window));
            erosion.set_limits(self.area.limits);
            erosion.set_branching(self.area.seed, BRANCHING);
            erosion.set_rock(Some(rock));
            erosion.set_water_device(water.filter(|_| self.area.particles.is_some()));
            let brushes: Vec<ErodeBrush> = (circles.iter())
                .map(|&(center, radius)| ErodeBrush {
                    center,
                    radius,
                    hardness: 0.0,
                    flow: 1.0,
                })
                .collect();
            let erode = self.area.erosion;
            let draft = usize::from(self.area.draft);
            let (steps, strength) = match self.area.particles {
                Some(_) => (FIRST_STEPS[draft], FIRST * erode * EROSION),
                None => (STEPS[draft], erode * EROSION),
            };
            // The last steps have particles.
            let runs = self.area.particles.map_or(0, |_| {
                (erode * PARTICLE_STEPS[draft] as f64).ceil() as usize
            });
            let particles = self.area.particles.map(|settings| ParticleBrush {
                settings: ParticleSettings {
                    time: (erode * PARTICLE_MYR / runs as f64) as f32,
                    ease: PARTICLE_EASE,
                    ..settings
                },
                world_km: self.area.world_km,
                runs: 1,
            });
            let ground = particles.map(|_| work.snapshot());
            for k in 0..steps + runs {
                if stop() {
                    erosion.end_water();
                    return None;
                }
                let step = match &particles {
                    Some(particles) if k >= steps => erosion.particle_step(&brushes, particles),
                    _ => erosion.steps(&brushes, strength / steps as f64, 1),
                };
                for (all, rect) in rects.iter_mut().zip(step.rects()) {
                    *all = match (*all, rect) {
                        (Some(a), Some(b)) => Some(a.union(b)),
                        (a, b) => a.or(b),
                    };
                }
                work.erode(&step);
            }
            erosion.end_water();
            // The rivers of the particles also fill the hollows. The part of
            // a hollow outside the area stays, so the fill has a cliff there.
            if let Some(ground) = ground {
                for (face, rect) in rects.iter().enumerate() {
                    let Some(rect) = *rect else { continue };
                    let (mut top, mut levels) = (Vec::new(), Vec::new());
                    ground.read_rect(face, rect, &mut top);
                    work.read_rect(face, rect, &mut levels);
                    for (level, top) in levels.iter_mut().zip(top) {
                        *level = (*level).min(top);
                    }
                    work.store_rect(face, rect, &levels);
                }
            }
        }
        if stop() {
            return None;
        }
        self.rock = (map.rock()).map(|old| self.tilted(old, map, &work, &tiles_of(&rects)));
        for (face, rect) in rects.into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            let mut levels = Vec::new();
            work.read_rect(face, rect, &mut levels);
            self.levels.push((face, rect, levels));
        }
        Some(())
    }

    /// The cells of the erosion.
    fn window(&self, circles: &[(V3, f64)], face_size: usize) -> Window {
        if self.area.particles.is_none() {
            return circle_window_of(circles, face_size, CELLS);
        }
        let texel_km = std::f64::consts::FRAC_PI_2 * self.area.world_km / face_size as f64;
        // A draft has cells of two times the size.
        let (mut most, cell_km) = if self.area.draft {
            (PARTICLE_CELLS / 2, 2.0 * PARTICLE_CELL_KM)
        } else {
            (PARTICLE_CELLS, PARTICLE_CELL_KM)
        };
        let mut window = circle_window_of(circles, face_size, most);
        while (2 * window.cell) as f64 * texel_km <= cell_km && most > PARTICLE_LEAST_CELLS {
            most /= 2;
            window = circle_window_of(circles, face_size, most);
        }
        window
    }

    /// The signed distance to the edge of the area, in radians. It is positive
    /// inside the area.
    fn inside(&self, p: V3) -> f64 {
        self.grid.sample_at(&self.grid.signed, p)
    }

    /// The part of the rise at a direction, from 0 to 1.
    fn rise_at(&self, p: V3) -> f64 {
        smoothstep(0.0, self.ramp, self.inside(p))
    }

    /// The levels of a rectangle after the rise.
    fn raised(&self, map: &Heightmap, face: usize, rect: TexelRect) -> Vec<u16> {
        let (e, limits) = (map.elevation(), self.area.limits);
        let mut levels = Vec::new();
        map.read_rect(face, rect, &mut levels);
        let deep = ROUGH * self.area.height_m;
        let size = ROUGH_KM / self.area.world_km;
        let seed = self.area.seed ^ 77;
        let width = rect.x1 - rect.x0;
        par::rows(&mut levels, width, |y, row| {
            for (x, level) in row.iter_mut().enumerate() {
                let old = e.meters(*level);
                if old <= 0.0 {
                    continue;
                }
                let p = map.texel_dir(face, rect.x0 + x, rect.y0 + y);
                let part = self.rise_at(p);
                if part > 0.0 {
                    let hollow = part * deep * (1.0 - fractal(p, size, seed));
                    let up = (self.lift(p) - hollow) * smoothstep(0.0, COAST_M, old);
                    let new = limits.apply(f64::from(*level), f64::from(e.level(old + up)));
                    *level = new.clamp(0.0, 65535.0) as u16;
                }
            }
        });
        levels
    }

    /// The brushes of the erosion: a center and a radius, in radians.
    fn circles(&self) -> Vec<(V3, f64)> {
        let (x0, y0) = self.grid.origin;
        let (x1, y1) = self.grid.end;
        let mut circles = Vec::new();
        let mut radius = BRUSH * self.size;
        // A larger brush covers a place that is deeper inside than this.
        let mut most = f64::INFINITY;
        while radius > 3.0 * self.grid.cell {
            let step = BRUSH_STEP * radius;
            // The lattice is fixed to the first place of the paint.
            let places = |from: f64, to: f64| {
                ((from / step).floor() as i64..=(to / step).ceil() as i64)
                    .map(move |k| k as f64 * step)
            };
            for y in places(y0, y1) {
                for x in places(x0, x1) {
                    let p = self.grid.plane.dir_at(x, y);
                    let inside = self.inside(p);
                    if inside >= INSET * radius && inside < most {
                        circles.push((p, radius));
                    }
                }
            }
            most = INSET * radius;
            radius *= 0.6;
        }
        circles
    }

    /// The random layers, from the top down. Hard and soft layers alternate.
    fn lay_beds(&self) -> Vec<Bed> {
        // The largest depth and the largest height of the layers in the area.
        let (x0, y0) = self.grid.origin;
        let (x1, y1) = self.grid.end;
        let far = x0.abs().max(x1).hypot(y0.abs().max(y1)) + self.size;
        let reach = 1.5 * far * self.meters_per_radian() + 9e3;
        // The layers grow from the middle, so a larger area has the same ones.
        let side = |sign: f64| {
            let salt = if sign > 0.0 { 17 } else { 19 };
            let seed = self.area.seed.wrapping_add(salt);
            let mut beds = Vec::new();
            let mut top = 0.0;
            let mut k = 0;
            while top < reach {
                let hard = (k % 2 == 0) == (sign > 0.0);
                let [thickness, hardness] = if hard { HARD } else { SOFT };
                let between = |(low, high): (f64, f64), t: f64| low + (high - low) * t;
                // Most layers are thin, and a few are thick.
                let thickness = between(thickness, random(seed, 4 * k).powf(1.6));
                let hardness = between(hardness, random(seed, 4 * k + 1));
                let parts = if hard {
                    1
                } else {
                    (thickness / PART_M).ceil() as u32
                };
                let salt = 9000 + 16 * k;
                let edge = |j: u32| {
                    let shift = if j == 0 || j == parts {
                        0.0
                    } else {
                        0.6 * (random(seed, salt + 1 + j) - 0.5)
                    };
                    top + thickness * (f64::from(j) + shift) / f64::from(parts)
                };
                for part in 0..parts {
                    // Harder and softer parts alternate.
                    let sign_of_part = if (part % 2 == 0) == (random(seed, salt) < 0.5) {
                        1.0
                    } else {
                        -1.0
                    };
                    let change = 0.5 + 0.5 * random(seed.wrapping_add(100), salt + 1 + part);
                    let change = sign_of_part * change * PART_HARDNESS;
                    beds.push(Bed {
                        bottom: if sign > 0.0 {
                            edge(part + 1)
                        } else {
                            -edge(part)
                        },
                        hardness: if parts == 1 {
                            hardness
                        } else {
                            (hardness + change).max(0.0)
                        },
                        hard,
                    });
                }
                top += thickness;
                k += 1;
            }
            beds
        };
        let mut beds = side(-1.0);
        beds.reverse();
        beds.extend(side(1.0));
        beds
    }

    /// The meters that the layers go down in one radian.
    fn meters_per_radian(&self) -> f64 {
        self.area.world_km * 1000.0 * self.area.angle.to_radians().tan()
    }

    /// The bottoms of the layers that can be in the ground, from the top down:
    /// the elevation in meters and the number of the layer.
    fn bottoms(&self, p: V3, up: f64, ground: f64) -> Vec<(f64, usize)> {
        let first = (self.beds).partition_point(|bed| up - bed.bottom > ground + WAVES_M);
        // The noise at a direction. Another `shift` gives another noise.
        let noise = |size: f64, shift: [f64; 3], salt: u32| {
            let mut place = scale(p, 1.0 / (size * self.size));
            for (c, shift) in place.iter_mut().zip(shift) {
                *c += shift;
            }
            noise3(place, self.area.seed.wrapping_add(salt))[0]
        };
        let mut bottoms: Vec<(f64, usize)> = Vec::new();
        for (k, bed) in self.beds.iter().enumerate().skip(first) {
            let waves = WAVES.map(|(size, high, apart, salt)| {
                let shift = [0.61, 0.53, 0.59].map(|step| step * bed.bottom / apart);
                high * noise(size, shift, salt)
            });
            let z = up - bed.bottom + waves.iter().sum::<f64>();
            if let (true, Some(top)) = (bed.hard, bottoms.last_mut()) {
                let shift = [7.3, 5.9, 8.7].map(|step| step * k as f64);
                let part = smoothstep(THIN.0, THIN.1, noise(THIN_SIZE, shift, 71));
                top.0 = z + (top.0 - z).max(0.0) * part;
            }
            bottoms.push((z, k));
            if up - bed.bottom < -WAVES_M {
                break;
            }
        }
        bottoms
    }

    /// The distances of a direction down the tilt and across it, in radians.
    fn place(&self, p: V3) -> (f64, f64) {
        let (x, y) = self.grid.plane.to_plane(p);
        let (s, c) = (self.area.direction.to_radians() + self.north()).sin_cos();
        (x * s + y * c, x * c - y * s)
    }

    /// The distance down the tilt, in radians. It is smaller at the sides of
    /// the area than in the middle, so the ridges are wide open arcs.
    fn down(&self, p: V3) -> f64 {
        let (down, across) = self.place(p);
        let far = 1.3 * self.size;
        down - (far.hypot(across) - far)
    }

    /// The bends that all the layers have, as a part of the size. The layers
    /// are lower where it is positive.
    fn bend(&self, p: V3) -> f64 {
        let wave = |size: f64, salt: u32| {
            let seed = self.area.seed.wrapping_add(salt);
            noise3(scale(p, 1.0 / (size * self.size)), seed)[0]
        };
        0.3 * wave(0.8, 3) + 0.09 * wave(0.3, 5) + 0.03 * wave(0.1, 7)
    }

    /// The rise of the ground before the erosion, in meters. The ground goes
    /// down with the layers, and it is higher where the layers bend up.
    fn lift(&self, p: V3) -> f64 {
        let part = self.rise_at(p);
        if part <= 0.0 {
            return 0.0;
        }
        let (from, to) = self.along;
        let t = ((self.down(p) - from) / (to - from).max(1e-9)).clamp(0.0, 1.0);
        let slope = 1.0 - SLOPE * t;
        let swell = -self.bend(p);
        part * self.area.height_m * (slope + swell).max(0.0)
    }

    /// How far the layers go up at a direction, in meters.
    fn rise(&self, p: V3) -> f64 {
        let down = self.down(p);
        // In a few places, the noise makes a low dome or a shallow basin.
        let ragged = self.size * self.bend(p);
        // The angle goes from small to large and back.
        let turn = 5.0 / self.size;
        let phase = std::f64::consts::TAU * random(self.area.seed.wrapping_add(29), 1);
        let place = down + ragged;
        let change = CHANGE * ((place * turn + phase).sin() - phase.sin()) / turn;
        -(place + change) * self.meters_per_radian()
    }

    /// The angle from the vertical axis of the plane to north, in radians.
    fn north(&self) -> f64 {
        let plane = self.grid.plane;
        let (x, y) = (plane.east[2], plane.north[2]);
        if x.hypot(y) < 1e-9 { 0.0 } else { x.atan2(y) }
    }

    /// The rock `old` with the tilted layers, for the ground `after`. `before`
    /// is the ground from before the stroke.
    fn tilted(
        &self,
        old: &RockMap,
        before: &Heightmap,
        after: &Heightmap,
        keys: &[(usize, usize, usize)],
    ) -> RockMap {
        let n = before.face_size();
        let high = par::tasks(keys.len(), |k| {
            before.rock_ground(old, keys[k]).into_iter().max()
        });
        let high = high.into_iter().flatten().max().unwrap_or(0);
        let hardness: Vec<f64> = self.beds.iter().map(|bed| bed.hardness).collect();
        old.tilted(
            keys,
            &hardness,
            high,
            |key| [before, after].map(|map| map.rock_ground(old, key)),
            |face, x, y, ground| {
                let p = texel_dir(n, face, x, y);
                // The edge is ragged.
                let seed = self.area.seed;
                let edge = 0.03 * self.size * noise3(scale(p, 1.0 / (0.12 * self.size)), seed)[1];
                let inside = self.inside(p);
                (inside > 0.0 && inside + edge > 0.0).then(|| {
                    let up = self.rise(p);
                    TiltPlace {
                        bottoms: self.bottoms(p, up, ground.into()),
                        up: up + self.lift(p),
                    }
                })
            },
        )
    }
}

/// The face, the column, and the row of each tile of rectangles.
pub(crate) fn tiles_of(rects: &[Option<TexelRect>; FACES]) -> Vec<(usize, usize, usize)> {
    let mut keys = Vec::new();
    for (face, rect) in rects.iter().enumerate() {
        let Some(rect) = rect else { continue };
        for row in rect.y0 / TILE_SIZE..=(rect.y1 - 1) / TILE_SIZE {
            for column in rect.x0 / TILE_SIZE..=(rect.x1 - 1) / TILE_SIZE {
                keys.push((face, column, row));
            }
        }
    }
    keys
}

impl Heightmap {
    /// Puts the ground of a tilt into the heightmap. The heightmap holds the
    /// ground from before the stroke. Returns the rectangle of each face that
    /// holds the texels of the change.
    pub fn tilt(&mut self, tilt: &Tilt) -> [Option<TexelRect>; FACES] {
        for (face, rect, levels) in &tilt.levels {
            self.store_rect(*face, *rect, levels);
        }
        tilt.rects()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    const N: usize = 512;

    /// An area with a radius of about 600 km at the middle of face 0.
    fn area() -> TiltArea {
        let ring: Vec<V3> = (0..24)
            .map(|k| {
                let a = std::f64::consts::TAU * f64::from(k) / 24.0;
                lonlat_to_dir(6.0 * a.cos(), 5.0 * a.sin())
            })
            .collect();
        TiltArea {
            rings: vec![ring],
            anchor: lonlat_to_dir(0.0, 0.0),
            angle: TILT_ANGLE,
            direction: TILT_DIRECTION,
            height_m: TILT_HEIGHT_M,
            erosion: TILT_EROSION,
            particles: None,
            world_km: 6371.0,
            seed: 4,
            limits: Limits::default(),
            draft: false,
        }
    }

    fn rock_only() -> TiltArea {
        TiltArea {
            height_m: 0.0,
            erosion: 0.0,
            ..area()
        }
    }

    /// A plain at 200 m, with rock layers.
    fn plain() -> Heightmap {
        let mut map = Heightmap::new(N, 0);
        let level = map.elevation().level(200.0);
        for y in 0..N {
            for x in 0..N {
                map.set(0, x, y, level);
            }
        }
        map.set_rock(Some(RockMap::new(N, 1)));
        map
    }

    fn lay(area: TiltArea, map: &mut Heightmap) {
        let tilt = Tilt::new(area, map);
        map.begin_stroke();
        map.tilt(&tilt);
        map.set_rock(tilt.rock().cloned());
        map.end_stroke();
    }

    /// The table of the types and the cells of each tile.
    fn cells(rock: &RockMap) -> impl PartialEq + use<> {
        let tiles: Vec<_> = (rock.tiles().into_iter())
            .map(|key| (key, rock.tile(key)))
            .collect();
        (rock.types().clone(), tiles)
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        (0..N * N)
            .map(|k| map.get(0, (k % N) as i64, (k / N) as i64))
            .collect()
    }

    /// The hardness of the rock at the surface along the equator.
    fn tops(map: &Heightmap) -> Vec<f64> {
        let rock = map.rock().unwrap();
        (-40..=40)
            .map(|k| {
                let pieces = rock.pieces_at(lonlat_to_dir(0.1 * f64::from(k), 0.0));
                pieces.first().map_or(-1.0, |p| rock.types()[&p.0])
            })
            .collect()
    }

    #[test]
    fn equal_tilts_on_equal_ground_are_equal() {
        let [a, b, other] = [4, 4, 5].map(|seed| {
            let mut map = plain();
            lay(TiltArea { seed, ..area() }, &mut map);
            map
        });
        assert_eq!(levels(&a), levels(&b));
        assert!(cells(a.rock().unwrap()) == cells(b.rock().unwrap()));
        assert_ne!(levels(&a), levels(&other));
    }

    fn with_particles() -> TiltArea {
        TiltArea {
            particles: Some(ParticleSettings::default()),
            ..area()
        }
    }

    #[test]
    fn the_particles_give_equal_and_other_ground() {
        let [a, b, without] = [with_particles(), with_particles(), area()].map(|area| {
            let mut map = plain();
            lay(area, &mut map);
            map
        });
        assert_eq!(levels(&a), levels(&b));
        assert!(cells(a.rock().unwrap()) == cells(b.rock().unwrap()));
        assert_ne!(levels(&a), levels(&without));
    }

    #[test]
    fn the_width_of_the_rivers_changes_the_ground_of_the_particles() {
        let [thin, wide] = [2.5, 250.0].map(|width_km| {
            let mut map = plain();
            let settings = ParticleSettings {
                width_km,
                ..ParticleSettings::default()
            };
            let particles = Some(settings);
            lay(
                TiltArea {
                    particles,
                    ..area()
                },
                &mut map,
            );
            levels(&map)
        });
        assert_ne!(thin, wide);
    }

    #[test]
    fn the_particles_do_not_raise_the_ground() {
        // Water needs a slope, so this ground has hills.
        let mut hills = plain();
        for k in 0..N * N {
            let p = hills.texel_dir(0, k % N, k / N);
            let level = hills.elevation().level(200.0 + 100.0 * fractal(p, 0.03, 1));
            hills.set(0, k % N, k / N, level);
        }
        let mut map = hills.snapshot();
        let flat = TiltArea {
            height_m: 0.0,
            ..with_particles()
        };
        lay(flat, &mut map);
        let before = levels(&hills);
        assert_ne!(levels(&map), before);
        assert!(
            levels(&map)
                .iter()
                .zip(&before)
                .all(|(new, old)| new <= old)
        );
    }

    #[test]
    fn the_layers_go_down_in_one_direction_across_a_wide_area() {
        let tilt = Tilt::new(rock_only(), &plain());
        for lat in [-8.0, 0.0, 8.0] {
            let down: Vec<f64> = (-20..=20)
                .map(|k| tilt.down(lonlat_to_dir(-f64::from(k), lat)))
                .collect();
            assert!(down.is_sorted_by(|a, b| a < b), "{down:?}");
        }
    }

    #[test]
    fn a_tilt_with_no_rise_and_no_erosion_changes_only_the_rock() {
        let before = plain();
        let mut map = before.snapshot();
        lay(rock_only(), &mut map);
        assert_eq!(levels(&map), levels(&before));
        let mut kinds = tops(&map);
        kinds.dedup();
        assert!(kinds.len() > 2, "{kinds:?}");
    }

    #[test]
    fn the_erosion_wears_the_ground_and_the_rock_fits_it() {
        for area in [area(), with_particles()] {
            wears(area);
        }
    }

    fn wears(area: TiltArea) {
        let mut map = plain();
        lay(area, &mut map);
        assert_ne!(levels(&map), levels(&plain()));
        let rock = map.rock().unwrap();
        for k in -30..=30 {
            let p = lonlat_to_dir(0.1 * f64::from(k), 0.7);
            let (face, x, y) = crate::rock::texel_at(N, p);
            let thick: u32 = rock.pieces_at(p).iter().map(|p| u32::from(p.1)).sum();
            let ground = map.elevation().meters(map.get(face, x as i64, y as i64));
            assert!((f64::from(thick) - ground).abs() <= 1.0, "{thick} {ground}");
        }
    }

    #[test]
    fn one_undo_puts_back_the_ground_and_the_rock() {
        for area in [area(), with_particles(), rock_only()] {
            let before = plain();
            let mut map = before.snapshot();
            lay(area, &mut map);
            map.undo();
            assert_eq!(levels(&map), levels(&before));
            assert!(map.rock().unwrap().same(before.rock().unwrap()));
        }
    }

    #[test]
    fn a_tilt_keeps_the_layers_that_are_there() {
        let mut map = plain();
        lay(rock_only(), &mut map);
        let kinds: Vec<u8> = map.rock().unwrap().types().keys().copied().collect();
        let first = tops(&map);
        // The second tilt uses other beds, but the old layers fill the ground.
        let turned = TiltArea {
            seed: 9,
            direction: 0.0,
            ..rock_only()
        };
        lay(turned.clone(), &mut map);
        let kept = tops(&map)
            .iter()
            .zip(&first)
            .filter(|(a, b)| a == b)
            .count();
        let mut fresh = plain();
        lay(turned, &mut fresh);
        let laid = (tops(&fresh).iter().zip(&first))
            .filter(|(a, b)| a == b)
            .count();
        assert!(kept > laid, "{kept} {laid}");
        assert!(
            kinds
                .iter()
                .all(|k| map.rock().unwrap().types().contains_key(k))
        );
    }

    #[test]
    fn the_direction_and_the_angle_change_the_layers() {
        let rock = |area: TiltArea| Tilt::new(area, &plain()).rock().unwrap().clone();
        let first = rock(rock_only());
        for area in [
            TiltArea {
                direction: 90.0,
                ..rock_only()
            },
            TiltArea {
                angle: 1.0,
                ..rock_only()
            },
        ] {
            assert!(cells(&first) != cells(&rock(area)));
        }
    }

    #[test]
    fn a_later_erosion_takes_less_from_the_hard_layers() {
        let mut map = plain();
        let area = TiltArea {
            erosion: 0.0,
            ..area()
        };
        lay(area.clone(), &mut map);
        let before = levels(&map);
        let hardness: Vec<f64> = {
            let rock = map.rock().unwrap();
            (0..N * N)
                .map(|k| {
                    let pieces = rock.pieces_at(texel_dir(N, 0, k % N, k / N));
                    pieces.first().map_or(-1.0, |p| rock.types()[&p.0])
                })
                .collect()
        };
        let brush = ErodeBrush {
            center: area.anchor,
            radius: 0.07,
            hardness: 0.5,
            flow: 1.0,
        };
        let window = circle_window_of(&[(brush.center, brush.radius)], N, CELLS);
        let mut erosion = Erosion::window_alone(&WindowHeights::new(&map, window));
        erosion.set_rock(map.rock().cloned());
        for _ in 0..8 {
            let step = erosion.steps(&[brush], 8.0, 1);
            map.erode(&step);
        }
        let mut lost = [(0.0, 0usize); 2];
        for (k, level) in levels(&map).into_iter().enumerate() {
            let p = texel_dir(N, 0, k % N, k / N);
            if crate::math::dot(p, area.anchor) < 0.05f64.cos() {
                continue;
            }
            let side = usize::from(hardness[k] > 0.5);
            lost[side].0 += f64::from(before[k]) - f64::from(level);
            lost[side].1 += 1;
        }
        let [soft, hard] = lost.map(|(sum, count)| sum / count.max(1) as f64);
        assert!(soft > hard, "{soft} {hard}");
    }

    #[test]
    fn ground_with_no_rock_layers_gets_the_ridges_and_no_rock() {
        let mut map = plain();
        map.set_rock(None);
        let tilt = Tilt::new(area(), &map);
        assert!(tilt.rock().is_none());
        let before = levels(&map);
        map.tilt(&tilt);
        assert_ne!(levels(&map), before);
    }

    #[test]
    fn a_stopped_build_gives_nothing() {
        assert!(Tilt::new_until(area(), &plain(), None, &|| true).is_none());
    }
}
