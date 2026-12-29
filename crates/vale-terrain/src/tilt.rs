//! The tilt brush. It lays tilted rock layers under a painted area, or it
//! tilts the layers that are there.

use crate::area::{AreaGrid, Plane};
use crate::heightmap::{Heightmap, TILE_SIZE, noise3};
use crate::math::{V3, add, normalize, scale};
use crate::rock::{Bed, RockMap, TiltPlace, texel_dir};

/// The layers of one set, from the top down: the thickness in meters and the
/// hardness.
const LAYERS: [(f64, f64); 8] = [
    (260.0, 0.2),
    (340.0, 0.8),
    (550.0, 0.25),
    (330.0, 0.95),
    (670.0, 0.1),
    (350.0, 0.7),
    (800.0, 0.2),
    (300.0, 0.9),
];

/// How the layers fill a wide area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TiltSet {
    /// The set one time, with plain rock on both sides.
    Once,
    /// The set again and again. Each layer has its own thickness.
    Repeat,
}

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
    pub set: TiltSet,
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

fn random(seed: u32, k: i64) -> f64 {
    let p = [k as f64 * 0.731 + 0.37, 0.61, 0.43];
    0.5 + 0.5 * noise3(scale(p, 7.3), seed)[0].clamp(-1.0, 1.0)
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

    /// The layers, from the top down.
    fn lay(&self) -> Vec<Bed> {
        let spec = &self.spec;
        let total: f64 = LAYERS.iter().map(|l| l.0).sum::<f64>() * spec.thickness;
        // The largest depth and the largest height of the layers.
        let reach = 2.2 * self.half * spec.world_km * 1000.0 * spec.angle.to_radians().tan() + 9e3;
        let mut beds = vec![Bed {
            bottom: match spec.set {
                TiltSet::Once => -0.5 * total,
                TiltSet::Repeat => -reach,
            },
            hardness: None,
        }];
        let mut bottom = beds[0].bottom;
        for k in 0.. {
            let once = spec.set == TiltSet::Once;
            if (once && k >= LAYERS.len()) || bottom > reach || beds.len() > 4000 {
                break;
            }
            let (thickness, hardness) = LAYERS[k % LAYERS.len()];
            let vary = if once {
                1.0
            } else {
                0.5 + 1.1 * random(spec.seed.wrapping_add(17), k as i64)
            };
            bottom += thickness * spec.thickness * vary;
            beds.push(Bed {
                bottom,
                hardness: Some(hardness),
            });
        }
        beds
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
        // The slope of each noise is small against 1, so the layers keep their
        // direction.
        let ragged =
            self.half * (0.22 * wave(0.8, 3) + 0.05 * wave(0.3, 5) + 0.018 * wave(0.09, 7));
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
            |face, x, y| {
                let p = texel_dir(n, face, x, y);
                // The edge is ragged.
                let ragged = 0.03 * self.half;
                let edge = ragged * noise3(scale(p, 1.0 / (0.12 * self.half)), self.spec.seed)[1];
                (self.grid.sample_at(&self.grid.signed, p) + edge > 0.0).then(|| {
                    let up = self.rise(p);
                    TiltPlace {
                        top: up + 200.0,
                        up,
                        weak: self.weak(p),
                    }
                })
            },
        ))
    }
}
