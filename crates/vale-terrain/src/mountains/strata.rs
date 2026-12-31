//! The rock of the Mountains mode.
//!
//! The rock is that of a range like the Alps. Sheets of rock lie along the edge
//! of the area and go down steeply toward its middle. Most of a sheet is hard,
//! so branching valleys cut it, and a thin soft layer holds a long valley. Long
//! folds bend the sheets, and each fold ends along the range. Soft rock is at
//! the foot, and schist is behind the sheets. Below them is a hard core, which
//! comes to the surface in long massifs.

use super::*;
use crate::rock::{RockMap, RockReader, TiltPlace, texel_dir};
use crate::tilt::tiles_of;

/// How the rock and the mountains of an area change each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MountainRock {
    /// Whether plain rock gets the layers of the mode. If not, the rock keeps
    /// only the layers that are there.
    pub lay: bool,
    /// How much hard rock slows the flood that grows the network.
    pub flood: f64,
    /// How much steeper the beds of the rivers are in hard rock.
    pub climb: f64,
    /// How much steeper the hillsides are in hard rock.
    pub hill: f64,
    /// How far the layers from before the stroke go up in the middle of the
    /// area, as a part of the relief.
    pub lift: f64,
}

impl Default for MountainRock {
    fn default() -> MountainRock {
        MountainRock {
            lay: true,
            flood: 0.3,
            climb: 0.5,
            hill: 0.7,
            lift: 0.5,
        }
    }
}

/// The rise of a layer in meters for each kilometer: an angle of 35 degrees.
/// In steep layers, a ridge and the valley beside it have the rock that the
/// network read there. In flat ones, a layer comes to the surface far from it.
const DIP: f64 = 700.0;
/// The layers of one sheet from the outside in: the start and the hardness in
/// the zone of the sheets, in the foot, and in the schist. The starts are
/// heights in meters.
const LAYERS: [(f64, [f64; 3]); 4] = [
    (0.0, [0.15, 0.2, 0.2]),
    (4500.0, [0.85, 0.25, 0.75]),
    (16500.0, [0.4, 0.2, 0.35]),
    (19500.0, [0.7, 0.5, 0.65]),
];
/// The layer that ends in places.
const ENDS: i64 = 0;
/// The thickness of a sheet, and the change of the start of a layer, in meters.
const SHEET_M: f64 = 29000.0;
const SHIFT_M: f64 = 1750.0;
/// The height of a fold in meters, its width in kilometers, and its least width
/// in lattice cells.
const FOLD_M: f64 = 5500.0;
const FOLD_KM: f64 = 26.0;
const FOLD_CELLS: f64 = 10.0;
/// The sheets differ in hardness by up to this number, in `VARIANTS` steps.
const VARIETY: f64 = 0.1;
const VARIANTS: usize = 3;
const KINDS: usize = 3 * LAYERS.len() * VARIANTS;
const CORE_HARDNESS: f64 = 0.95;
/// The distance from the edge over which its effect on the direction of the
/// sheets gets small, in a narrow area and in a wide one, in `SIZE_KM`.
const EDGE: (f64, f64) = (1.5, 0.45);
/// In a wide area, the sheets lie in one direction from the seed. The first
/// number is the strength of that direction, and the second one is the distance
/// in `SIZE_KM` over which it stays the same. The last number is the noise in
/// it, in kilometers.
const TURN: (f64, f64, f64) = (0.5, 3.0, 35.0);
/// The rock changes the network from the first part of the half-width of the
/// area on, and it has its full effect at the second part. Near the foot, the
/// rivers thus go straight out of the area.
const FLOOD_FROM: (f64, f64) = (0.2, 0.65);
/// The hardness that changes no slope and no weight.
const NEUTRAL: f64 = 0.45;

const SALT_ROCK: u32 = 0x72_636b;

/// The rock over the lattice of the mountains.
#[derive(Clone, Debug)]
pub(super) struct Strata {
    pub spec: MountainRock,
    /// `SIZE_KM` in radians, and the kilometers of a radian.
    s: f64,
    world_km: f64,
    seed: u32,
    origin: (f64, f64),
    cell: f64,
    size: (usize, usize),
    /// The smooth distance to the foot in kilometers.
    inside: Vec<f64>,
    /// The elevation of the bottom of sheet 0, the elevation of the top of the
    /// core, and the lift of the older layers, in meters.
    base: Vec<f64>,
    core: Vec<f64>,
    up: Vec<f64>,
    /// The hardness at the surface that the mountains probably get.
    pub hard: Vec<f64>,
}

/// What `Strata` takes from the lattice.
pub(super) struct Lattice<'a> {
    pub plane: Plane,
    pub origin: (f64, f64),
    pub cell: f64,
    pub size: (usize, usize),
    pub foot: &'a [f64],
    pub half: &'a [f64],
    pub ground: &'a Ground,
}

impl Strata {
    pub fn new(
        spec: MountainRock,
        area: &MountainArea,
        map: &Heightmap,
        seed: u32,
        lattice: &Lattice,
    ) -> Strata {
        let s = SIZE_KM / area.world_km;
        let seed = seed ^ SALT_ROCK;
        let &Lattice {
            plane,
            origin,
            cell,
            size: (nx, ny),
            foot,
            half,
            ground,
        } = lattice;
        let km = area.world_km;
        let reach = ((0.08 * s / cell).round() as usize).max(1);
        let smooth = box_blur(&box_blur(foot, nx, ny, reach), nx, ny, reach);
        // The sheets follow a smoother edge, so they have no sharp bend in the
        // middle of the area.
        let reach = ((0.08 * s / cell).round() as usize).max(1);
        let strike = box_blur(&box_blur(foot, nx, ny, reach), nx, ny, reach);
        let (sin, cos) = (std::f64::consts::TAU * unit(hash(seed, 3, 0, 0))).sin_cos();
        let at = |k: usize| {
            (
                origin.0 + (k % nx) as f64 * cell,
                origin.1 + (k / nx) as f64 * cell,
            )
        };
        let height = area.height_m;
        let top_m = map.elevation().max;
        let fold_km = FOLD_KM.max(FOLD_CELLS * cell * km);
        // The bottom of the sheets, the core, and the lift.
        let places: Vec<[f64; 3]> = par::cells(nx * ny, |k| {
            let (x, y) = at(k);
            let f = smooth[k];
            // Deep inside a wide area, the edge has little effect, and the
            // sheets lie in one direction, so they do not make rings.
            let wide = smoothstep(0.8 * s, 1.5 * s, half[k]);
            let far = TURN.1 * s;
            let turn = TURN.0 * far * km * ((x * cos + y * sin) / far).sin()
                + TURN.2 * smooth2(x, y, 1.5 * s, seed ^ 8);
            let edge = (EDGE.0 + (EDGE.1 - EDGE.0) * wide) * s;
            let deep = edge * (1.0 - (-strike[k].max(0.0) / edge).exp());
            let across = deep * km
                + wide * turn
                + 8.0 * smooth2(x, y, 0.7 * s, seed ^ 1)
                + 5.0 * smooth2(x, y, 0.3 * s, seed ^ 2);
            let ground_m = ground.at(x, y);
            // A fold ends where its height goes through 0, and it goes on as
            // a fold in the other direction beside it.
            let tall = (1.7 * smooth2(x, y, 0.45 * s, seed ^ 6)).clamp(-1.0, 1.0);
            let phase =
                std::f64::consts::TAU * (across / fold_km) + 2.0 * smooth2(x, y, 0.7 * s, seed ^ 7);
            let fold = FOLD_M * tall * phase.sin();
            let base = ground_m + fold - across * DIP;
            // The massifs are long patches at a distance from the edge that
            // changes along it.
            let far = (0.4 + 0.12 * smooth2(x, y, 1.5 * s, seed ^ 3)) * s;
            let far = far.min(0.7 * half[k]);
            let patch = smoothstep(-0.05, 0.3, smooth2(x, y, s, seed ^ 4));
            let massif = patch * (-((f - far) / (0.15 * s)).powi(2)).exp();
            // Most massifs are on the side of the range that the seed gives, so
            // they do not bend around its ends.
            let (i, j) = (k % nx, k / nx);
            let slope = |a: usize, b: usize| strike[b] - strike[a];
            let gx = slope(k - usize::from(i > 0), k + usize::from(i + 1 < nx));
            let gy = slope(
                k - nx * usize::from(j > 0),
                k + nx * usize::from(j + 1 < ny),
            );
            let side = (gx * cos + gy * sin) / gx.hypot(gy).max(1e-12);
            let massif = massif * smoothstep(-0.1, 0.6, side);
            let rise = smoothstep(0.15 * s, 0.45 * s, f);
            let core = ground_m + 0.08 * fold + height * (-0.6 + 0.6 * rise + 1.1 * massif);
            let relief = relief_of(height, top_m, ground.rough_at(x, y));
            let up = spec.lift * relief * smoothstep(-0.03 * s, 0.25 * s, foot[k]);
            [base, core, up]
        });
        let [base, core, up] = [0, 1, 2].map(|part| places.iter().map(|p| p[part]).collect());
        let mut strata = Strata {
            spec,
            s,
            world_km: km,
            seed,
            origin,
            cell,
            size: (nx, ny),
            inside: smooth.iter().map(|f| f * km).collect(),
            base,
            core,
            up,
            hard: Vec::new(),
        };
        // The older layers at each lattice point.
        let old = match map.rock() {
            Some(rock) if !rock.is_empty() => {
                let dirs: Vec<V3> = (0..nx * ny)
                    .map(|k| {
                        let (x, y) = at(k);
                        plane.dir_at(x, y)
                    })
                    .collect();
                let types = rock.types();
                (RockReader::default().pieces(rock, &dirs).into_iter())
                    .map(|pieces| {
                        (pieces.into_iter())
                            .map(|(kind, m)| (types.get(&kind).copied(), f64::from(m)))
                            .collect()
                    })
                    .collect()
            }
            _ => Vec::<Vec<(Option<f64>, f64)>>::new(),
        };
        strata.hard = par::cells(nx * ny, |k| {
            if foot[k] <= 0.0 {
                return NEUTRAL;
            }
            let (x, y) = at(k);
            let part = 0.3 + 0.7 * smoothstep(0.0, 0.3 * s, smooth[k]);
            let heights =
                [0.6, 0.4, 0.2].map(|h| ground.rough_at(x, y).max(0.0) + h * part * height);
            let layers = strata.layers(x, y, heights[0]);
            let sum: f64 = (heights.iter())
                .map(|&z| {
                    let older = old
                        .get(k)
                        .and_then(|pieces| older_at(pieces, z - strata.up[k]));
                    older.unwrap_or_else(|| {
                        let layer = layers.iter().find(|layer| layer.0 < z);
                        layer.map_or(NEUTRAL, |layer| hardness_of(layer.1))
                    })
                })
                .sum();
            sum / heights.len() as f64
        });
        strata
    }

    pub fn at(&self, values: &[f64], x: f64, y: f64) -> f64 {
        bilinear(values, self.origin, self.cell, self.size, x, y)
    }

    /// How much steeper than plain rock the rock at a place makes a slope.
    pub fn steeper(hard: f64, amount: f64) -> f64 {
        (amount * (hard - NEUTRAL)).exp().clamp(0.6, 1.5)
    }

    /// The part of the slope of the hillsides at a place.
    pub fn hill_at(&self, x: f64, y: f64) -> f64 {
        Strata::steeper(self.at(&self.hard, x, y), self.spec.hill)
    }

    /// The weight that the rock adds to the flood at a lattice point, and the
    /// part of the seeded long valleys that stays there.
    pub fn flood_at(&self, k: usize, foot: f64, half: f64) -> (f64, f64) {
        let half = half.clamp(1e-9, FULL_WIDTH * self.s);
        let near = smoothstep(FLOOD_FROM.0, FLOOD_FROM.1, foot / half);
        let part = (2.0 * self.spec.flood).min(1.0);
        (
            self.spec.flood * (self.hard[k] - NEUTRAL) * near,
            1.0 - near * part * smoothstep(0.35, 0.6, self.hard[k]),
        )
    }

    /// A hash of the rock at a lattice point.
    pub fn mark(&self, k: usize) -> u64 {
        [&self.base, &self.core, &self.up, &self.hard]
            .iter()
            .fold(0, |mark: u64, values| {
                let bits = u64::from((values[k] as f32).to_bits());
                (mark ^ bits)
                    .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                    .rotate_left(23)
            })
    }

    /// The height at which a layer starts above the bottom of sheet 0, at a
    /// place of the plane, in meters.
    fn start(&self, x: f64, y: f64, k: i64) -> f64 {
        let n = LAYERS.len() as i64;
        let start = k.div_euclid(n) as f64 * SHEET_M + LAYERS[k.rem_euclid(n) as usize].0;
        let seed = hash(self.seed, k as u32, 11, 0);
        start + SHIFT_M * smooth2(x, y, 0.6 * self.s, seed).clamp(-1.0, 1.0)
    }

    /// The bottoms of the layers below the height `top`, from the top down:
    /// the elevation in meters and the number of the kind.
    fn layers(&self, x: f64, y: f64, top: f64) -> Vec<(f64, usize)> {
        if !self.spec.lay {
            return Vec::new();
        }
        let [inside, base, core] = [&self.inside, &self.base, &self.core].map(|v| self.at(v, x, y));
        let edge =
            inside / (self.s * self.world_km) + 0.05 * smooth2(x, y, 0.4 * self.s, self.seed ^ 5);
        let zone = if edge < 0.08 {
            1
        } else if edge < 0.38 {
            0
        } else {
            2
        };
        let mut bottoms = Vec::new();
        if top > core {
            let place = top - base;
            let n = LAYERS.len() as i64;
            let mut k = (place / SHEET_M * n as f64).ceil() as i64 + 2;
            // The start of the layer above.
            let mut above = self.start(x, y, k + 1);
            loop {
                let start = self.start(x, y, k);
                let i = k.rem_euclid(n);
                if i == ENDS {
                    // Where the layer ends, the layer above it comes down.
                    let seed = hash(self.seed, k as u32, 13, 0);
                    let part = smoothstep(-0.15, 0.3, smooth2(x, y, 0.5 * self.s, seed));
                    if let Some(last) = bottoms.last_mut() {
                        let (z, _): &mut (f64, usize) = last;
                        *z = base + start + (above - start) * part;
                    }
                }
                let z = base + start;
                let sheet = hash(self.seed, k.div_euclid(n) as u32, 12, 0) as usize % VARIANTS;
                bottoms.push((z, (zone * LAYERS.len() + i as usize) * VARIANTS + sheet));
                if z <= core.max(0.0) {
                    break;
                }
                above = start;
                k -= 1;
            }
            // The layers above the height stay out.
            let first = bottoms.iter().position(|b| b.0 < top).unwrap_or(0);
            bottoms.drain(..first);
            for bottom in &mut bottoms {
                bottom.0 = bottom.0.max(core);
            }
        }
        if core > 0.0 {
            bottoms.push((-1.0, KINDS));
        }
        bottoms
    }
}

/// The hardness of a kind.
fn hardness_of(kind: usize) -> f64 {
    if kind == KINDS {
        return CORE_HARDNESS;
    }
    let (row, sheet) = (kind / VARIANTS, kind % VARIANTS);
    let (zone, layer) = (row / LAYERS.len(), row % LAYERS.len());
    let change = VARIETY * (sheet as f64 / (VARIANTS - 1) as f64 * 2.0 - 1.0);
    LAYERS[layer].1[zone] + change
}

/// The hardness of the older layers at a height. The top one goes on above
/// the ground. `None`: the rock is plain there.
fn older_at(pieces: &[(Option<f64>, f64)], z: f64) -> Option<f64> {
    let mut bottom: f64 = pieces.iter().map(|p| p.1).sum();
    for &(hardness, thickness) in pieces {
        bottom -= thickness;
        if bottom < z {
            return hardness;
        }
    }
    None
}

impl Mountains {
    /// The rock of `before` with the layers of these mountains, for the ground
    /// `after`. `None`: `before` has no rock layers, or the mountains have no
    /// `MountainRock`.
    pub fn rock(&self, before: &Heightmap, after: &Heightmap) -> Option<RockMap> {
        let (old, strata) = (before.rock()?, self.strata.as_ref()?);
        let n = before.face_size();
        let keys = tiles_of(&self.rects_of(before, self.whole()));
        let high = par::tasks(keys.len(), |k| {
            let grounds = [before, after].map(|map| map.rock_ground(old, keys[k]));
            grounds.into_iter().flatten().max()
        });
        let high = high.into_iter().flatten().max().unwrap_or(0);
        let hardness: Vec<f64> = (0..=KINDS).map(hardness_of).collect();
        Some(old.tilted(
            &keys,
            &hardness,
            high,
            |key| [before, after].map(|map| map.rock_ground(old, key)),
            |face, tx, ty, ground| {
                let (x, y) = self.plane.to_plane(texel_dir(n, face, tx, ty));
                (self.foot_at(x, y) > 0.0).then(|| TiltPlace {
                    bottoms: strata.layers(x, y, ground.into()),
                    up: strata.at(&strata.up, x, y),
                })
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    const N: usize = 512;

    /// An area along the equator, from longitude -9 to `to` degrees.
    fn area(to: f64) -> MountainArea {
        let ring = (0..=20)
            .map(|k| (-9.0 + (to + 9.0) * f64::from(k) / 20.0, -2.0))
            .chain((0..=20).map(|k| (to - (to + 9.0) * f64::from(k) / 20.0, 2.0)))
            .map(|(lon, lat)| lonlat_to_dir(lon, lat))
            .collect();
        MountainArea {
            rings: vec![ring],
            anchor: lonlat_to_dir(-8.0, 0.0),
            height_m: MOUNTAINS_HEIGHT_M,
            world_km: 6371.0,
            seed: 5,
            limits: Limits::default(),
            plateau: 0.0,
            basins: 0.0,
            valleys: 0.3,
            variance: 0.5,
            divide: 0.5,
            rock: None,
            water: None,
        }
    }

    fn land() -> Heightmap {
        let mut map = Heightmap::new(N, Elevation::default().level(200.0));
        map.set_rock_detail(Some(1));
        map
    }

    /// The land after a stroke, with its rock.
    fn laid(mountains: &Mountains, before: &Heightmap) -> Heightmap {
        let mut map = before.snapshot();
        map.begin_stroke();
        map.mountains(mountains);
        map.set_rock(mountains.rock(before, &map));
        map.end_stroke();
        map
    }

    fn built(to: f64, rock: MountainRock) -> Heightmap {
        let before = land();
        laid(
            &Mountains::with_rock(area(to), &before, None, rock),
            &before,
        )
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        (0..N * N)
            .map(|k| map.get(0, (k % N) as i64, (k / N) as i64))
            .collect()
    }

    /// The pieces of the cells of face 0 with a longitude below `to` degrees.
    fn cells(map: &Heightmap, to: f64) -> Vec<Vec<(u8, u16)>> {
        let dirs: Vec<V3> = (0..N * N)
            .map(|k| texel_dir(N, 0, k % N, k / N))
            .filter(|p| p[1].atan2(p[0]).to_degrees() < to)
            .collect();
        RockReader::default().pieces(map.rock().unwrap(), &dirs)
    }

    #[test]
    fn equal_areas_give_equal_ground_and_rock() {
        let [a, b] = [0, 1].map(|_| built(4.0, MountainRock::default()));
        assert_eq!(levels(&a), levels(&b));
        assert_eq!(a.rock(), b.rock());
        assert!(!a.rock().unwrap().is_empty());
    }

    #[test]
    fn rock_with_no_effect_gives_the_mountains_without_rock() {
        let none = MountainRock {
            lay: false,
            flood: 0.0,
            climb: 0.0,
            hill: 0.0,
            lift: 0.0,
        };
        let mut plain = land();
        let mountains = Mountains::new(area(4.0), &plain);
        assert!(mountains.rock(&plain, &plain).is_none());
        plain.mountains(&mountains);
        let map = built(4.0, none);
        assert_eq!(levels(&map), levels(&plain));
        assert!(map.rock().unwrap().is_empty());
    }

    #[test]
    fn the_layers_add_up_to_the_ground() {
        let map = built(4.0, MountainRock::default());
        let grounds = levels(&map);
        let mut count = 0;
        for (k, level) in grounds.iter().enumerate() {
            let pieces = (map.rock().unwrap()).pieces_at(texel_dir(N, 0, k % N, k / N));
            if pieces.is_empty() {
                continue;
            }
            let sum: f64 = pieces.iter().map(|p| f64::from(p.1)).sum();
            assert_eq!(sum, map.elevation().meters(*level).floor(), "texel {k}");
            count += 1;
        }
        assert!(count > 100, "{count} cells have layers");
    }

    #[test]
    fn more_paint_keeps_the_rock_far_from_it() {
        let before = land();
        let rock = MountainRock::default();
        let first = Mountains::with_rock(area(4.0), &before, None, rock);
        let more = Mountains::with_rock(area(12.0), &before, Some(&first), rock);
        let [a, b] = [&first, &more].map(|m| laid(m, &before));
        assert_eq!(cells(&a, 0.0), cells(&b, 0.0));
        assert_ne!(cells(&a, 12.0), cells(&b, 12.0));
    }
}
