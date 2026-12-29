//! The tilt brush. It lays tilted rock layers under a painted area, or it
//! tilts the layers that are there.

use crate::area::{AreaGrid, Plane};
use crate::heightmap::{Heightmap, TILE_SIZE, noise3};
use crate::math::{V3, add, normalize, scale};
use crate::rock::{Bed, RockMap, TiltPlace, texel_dir};

/// The least and the largest thickness of a layer in meters, and its softest
/// and hardest rock.
const HARD: [(f64, f64); 2] = [(80.0, 230.0), (0.6, 1.0)];
const SOFT: [(f64, f64); 2] = [(110.0, 480.0), (0.05, 0.3)];

/// The bottom of a layer goes up and down by about this height in meters, with
/// features of `SWELL_SIZE` half sizes of the area. Two layers with this
/// distance between them in meters have different shapes, so the ridges are not
/// parallel.
const SWELL_M: f64 = 260.0;
const SWELL_SIZE: f64 = 0.45;
const SWELL_DEPTH_M: f64 = 1000.0;

/// The settings of the tilt brush.
#[derive(Clone, Debug)]
pub struct TiltSpec {
    /// The outline of the painted area.
    pub rings: Vec<Vec<V3>>,
    /// The angle of the layers to the horizontal, in degrees.
    pub angle: f64,
    /// The direction in which the layers go down, in radians clockwise from
    /// north.
    pub direction: f64,
    /// How much the angle changes along the area, from 0 to 1. The mean stays.
    pub change: f64,
    /// How much the ridges bend, from 0 to 1.
    pub bend: f64,
    /// The scale of the thickness of the layers.
    pub thickness: f64,
    pub world_km: f64,
    pub seed: u32,
}

/// The tilted layers of an area.
pub struct Tilt {
    spec: TiltSpec,
    grid: AreaGrid,
    /// The middle and the half size of the area on the plane, in radians.
    middle: (f64, f64),
    half: f64,
    beds: Vec<Bed>,
}

/// A number from 0 to 1.
fn random(seed: u32, k: u32) -> f64 {
    let mut h = (u64::from(seed) << 32 | u64::from(k)).wrapping_add(0x9e37_79b9_7f4a_7c15);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

impl Tilt {
    pub fn new(spec: TiltSpec) -> Tilt {
        let sum = (spec.rings.iter().flatten()).fold([0.0; 3], |sum, &p| add(sum, p));
        let plane = Plane::new(normalize(sum));
        let mut middle = (0.0, 0.0);
        let mut half = 0.0;
        let grid = AreaGrid::new(plane, &spec.rings, 0.02, |[x0, y0, x1, y1]| {
            middle = (0.5 * (x0 + x1), 0.5 * (y0 + y1));
            half = 0.5 * (x1 - x0).hypot(y1 - y0);
            (half / 250.0).max(1e-5)
        });
        let mut tilt = Tilt {
            beds: Vec::new(),
            spec,
            grid,
            middle,
            half,
        };
        tilt.beds = tilt.lay();
        tilt
    }

    /// The random layers, from the top down. Hard and soft layers alternate.
    fn lay(&self) -> Vec<Bed> {
        let spec = &self.spec;
        // The largest depth and the largest height of the layers.
        let reach = 2.5 * self.half * spec.world_km * 1000.0 * spec.angle.to_radians().tan() + 9e3;
        let mut bottom = -reach;
        let mut beds = Vec::new();
        for k in 0..4000 {
            if bottom > reach {
                break;
            }
            let r = |part: u32| random(spec.seed.wrapping_add(17), 4 * k + part);
            let [thickness, hardness] = if k % 2 == 0 { HARD } else { SOFT };
            let between = |(low, high): (f64, f64), t: f64| low + (high - low) * t;
            // Most layers are thin, and a few are thick.
            bottom += spec.thickness * between(thickness, r(0).powf(1.6));
            beds.push(Bed {
                bottom,
                hardness: between(hardness, r(1)),
            });
        }
        beds
    }

    /// The bottoms of the layers that can be in the ground, from the top down:
    /// the elevation in meters and the number of the layer.
    fn bottoms(&self, p: V3, up: f64, ground: f64) -> Vec<(f64, usize)> {
        let swell = self.spec.bend * SWELL_M;
        let first = (self.beds).partition_point(|bed| up - bed.bottom > ground + 1.2 * swell);
        let mut bottoms = Vec::new();
        for (k, bed) in self.beds.iter().enumerate().skip(first) {
            let mut place = scale(p, 1.0 / (SWELL_SIZE * self.half));
            for (c, step) in place.iter_mut().zip([0.61, 0.53, 0.59]) {
                *c += step * bed.bottom / SWELL_DEPTH_M;
            }
            let wave = noise3(place, self.spec.seed.wrapping_add(53))[0];
            let z = up - bed.bottom + swell * wave;
            bottoms.push((z, k));
            if up - bed.bottom < -1.2 * swell {
                break;
            }
        }
        bottoms
    }

    /// How far the layers go up at a direction, in meters. It is 0 in the
    /// middle of the area.
    fn rise(&self, p: V3) -> f64 {
        let spec = &self.spec;
        let (x, y) = self.grid.plane.to_plane(p);
        let (x, y) = (x - self.middle.0, y - self.middle.1);
        let (s, c) = spec.direction.sin_cos();
        let down = x * s + y * c;
        let wave = |size: f64, salt: u32| {
            noise3(
                scale(p, 1.0 / (size * self.half)),
                spec.seed.wrapping_add(salt),
            )[0]
        };
        // The layers go down toward a point, so the ridges are arcs. The point
        // is far away if the ridges do not bend.
        let far = 1.3 * self.half / spec.bend.max(0.02);
        let across = x * c - y * s;
        let down = far - (far - down).hypot(across);
        // In a few places, the noise makes a low dome or a shallow basin.
        let ragged = spec.bend
            * self.half
            * (0.3 * wave(0.8, 3) + 0.09 * wave(0.3, 5) + 0.03 * wave(0.1, 7));
        // The angle goes from small to large and back.
        let turn = 5.0 / self.half;
        let phase = std::f64::consts::TAU * random(spec.seed.wrapping_add(29), 1);
        let place = down + ragged;
        let change = 0.85 * spec.change * ((place * turn + phase).sin() - phase.sin()) / turn;
        -(place + change) * spec.world_km * 1000.0 * spec.angle.to_radians().tan()
    }

    /// The strength of the hard layers at a direction. Narrow cracks cross the
    /// layers, so rivers cut gaps, and each ridge is lower in some parts.
    fn weak(&self, p: V3) -> usize {
        let at = |size: f64, salt: u32| {
            noise3(
                scale(p, 1.0 / (size * self.half)),
                self.spec.seed.wrapping_add(salt),
            )
        };
        let wide = 0.5 * (1.0 + at(0.5, 41)[0]);
        if at(0.35, 43)[1].abs() < 0.05 * wide {
            2
        } else if at(0.4, 47)[0] > 0.12 {
            1
        } else {
            0
        }
    }

    /// The rock of `map` with the tilted layers.
    pub fn rock(&self, map: &Heightmap) -> Option<RockMap> {
        let old = map.rock()?;
        let n = map.face_size();
        let mut keys = Vec::new();
        for (face, rect) in self.grid.rects(map).into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            for row in rect.y0 / TILE_SIZE..=(rect.y1 - 1) / TILE_SIZE {
                for column in rect.x0 / TILE_SIZE..=(rect.x1 - 1) / TILE_SIZE {
                    keys.push((face, column, row));
                }
            }
        }
        let high = (keys.iter())
            .flat_map(|&key| map.rock_ground(old, key))
            .max()
            .unwrap_or(0);
        Some(old.tilted(
            &keys,
            &self.beds,
            high,
            |key| map.rock_ground(old, key),
            |face, x, y, ground| {
                let p = texel_dir(n, face, x, y);
                // The edge is ragged.
                let ragged = 0.03 * self.half;
                let edge = ragged * noise3(scale(p, 1.0 / (0.12 * self.half)), self.spec.seed)[1];
                (self.grid.sample_at(&self.grid.signed, p) + edge > 0.0).then(|| {
                    let up = self.rise(p);
                    TiltPlace {
                        bottoms: self.bottoms(p, up, ground.into()),
                        up,
                        weak: self.weak(p),
                    }
                })
            },
        ))
    }
}
