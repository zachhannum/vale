//! The rock of a stroke of the uplift brush and of the range brush.
//!
//! The stroke lays a set of layers on the mean of the ground, and the uplift
//! bends it. The erosion of the stroke reads the bent layers and cuts them.
//! A low uplift makes a dome: rings of hard ridges and soft valleys around an
//! older core. A high one makes mountains: the layers are folded, and their
//! hardnesses differ less. A range makes a core of old hard rock, and beside it sheets of
//! younger layers that tilt toward the core, with one hard edge along each
//! ridge. Layers from before the stroke only go up with the ground.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::{FRAC_PI_2, PI};
use std::ops::Range;

use crate::folds::MeanGround;
use crate::heightmap::{Heightmap, Stamp, TILE_SIZE, hash, noise3, noise3x};
use crate::line::{LinePlace, smoothstep, unit};
use crate::math::{V3, angle, scale};
use crate::range::{RangeLine, RangePlan};
use crate::rock::{FoldPlace, LayerSet, RockMap, RockSet, RockTypesFull, texel_past};

type Key = (usize, usize, usize);

/// The half width of the filters of the mean ground, in brush radii.
const MEAN: f64 = 0.2;

/// How far the middle of a dome lifts its layers, for one pass of the brush
/// at its full strength, in meters. It is more than the ground rises, because
/// the rock above a real dome wore away while it rose.
const DOME_M: f64 = 3500.0;
/// Noise changes the lift of a dome by about this part, so its rings are not
/// even. The features have a size of 0.45 brush radii and smaller.
const DOME_NOISE: f64 = 0.3;

/// From the first height of an uplift to the second one, in meters, the open
/// dome becomes high mountains: tight folds with several hard cores.
const ALPINE_M: [f64; 2] = [300.0, 1500.0];
/// The height of the folds of high mountains in the rock, in meters.
const FOLD_M: f64 = 2300.0;
/// The lift of the middle of high mountains above the ground, in meters. The
/// folds bring the core up in some places and leave the younger rock in others.
const ALPINE_LIFT_M: f64 = 1500.0;
/// The mean hardness of the rock of high mountains. Pressure and heat made all
/// of it hard, so the contrast is lower by the part `ALPINE_EVEN`.
const ALPINE_HARD: f64 = 0.4;
const ALPINE_EVEN: f64 = 0.45;
/// The distance between two folds and the length of a fold, in brush radii.
const FOLD_GAP: f64 = 0.24;
const FOLD_LONG: f64 = 0.9;

/// A stroke lays no layers where the ground rises less than the first number
/// of meters, and it lays full layers from the second one on.
const DOME_EDGE_M: [f64; 2] = [5.0, 60.0];

/// The lift of the core of a range above the ground, in meters.
const CORE_M: f64 = 3600.0;
/// The core is full out to the first part of the width, and it ends at the
/// second one. Noise moves both by at most `CORE_SHIFT`.
const CORE: [f64; 2] = [0.2, 0.52];
const CORE_SHIFT: f64 = 0.12;

/// The lift of the layers at the outer edge of a sheet, in meters. At the
/// inner edge it is 0.
const SHEET_M: f64 = 1150.0;
/// The lift of the core for a chosen set, as a part of the depth of its lowest
/// layer. The lowest layer then comes to the surface only where the erosion is
/// deep, and the layers above it show too.
const SET_CORE: f64 = 0.6;
/// The depth of the lowest automatic layer in meters. A thinner set gets a
/// smaller lift of its sheets.
const SHEET_SET_M: f64 = 2300.0;
/// The change of the lift of a sheet along the range, in meters.
const WAVE_M: f64 = 260.0;
/// The sheets fade out if the ridges have less than this distance, in texels.
const SHEET_TEXELS: [f64; 2] = [4.0, 9.0];

/// A range that lays layers erodes with the erosion setting times this number,
/// so the valleys cut through the layers.
pub const BELT_ERODE_GAIN: f64 = 6.0;
/// The branching of the flow noise of that erosion.
pub const BELT_BRANCHING: f64 = 0.5;

/// While the pen draws, a range bends the rock again from this distance before
/// its new part on, in brush radii. The erosion of the new part reads no rock
/// before it.
const BELT_BACK: f64 = 4.0;

const SALT: u32 = 0x5d21_90e3;

/// The shape that a stroke gives its layers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StrataShape {
    /// The dome of an uplift. The number is the rise of the ground of one pass
    /// of the brush with no erosion, in meters.
    Dome(f64),
    /// The core and the sheets of a range.
    Belt,
}

/// What a stroke does to the rock layers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum StrataRock {
    /// It raises the layers that are there and lays none.
    Keep,
    /// It lays the layers of its shape. The seed changes them.
    #[default]
    Automatic,
    /// It lays this set with no change.
    Set(RockSet),
}

impl StrataRock {
    fn layers(self, shape: StrataShape, seed: u32) -> LayerSet {
        match self {
            StrataRock::Keep => LayerSet::none(),
            StrataRock::Automatic => automatic(shape, seed),
            StrataRock::Set(set) => LayerSet::of(&set),
        }
    }

    /// The lift of the core of a range in meters, and the part of the lift of
    /// its sheets.
    fn belt_lift(self) -> (f64, f64) {
        let StrataRock::Set(set) = self else {
            return (CORE_M, 1.0);
        };
        let (_, above) = set.layers().split_last().expect("a set has a layer");
        let depth: f64 = above.iter().map(|layer| layer.thickness_m).sum();
        let core = (SET_CORE * depth).min(CORE_M);
        (core, (depth / SHEET_SET_M).min(1.0))
    }

    /// Makes room for the layers of a stroke, as `RockMap::make_room` does.
    pub fn make_room(
        self,
        rock: &mut RockMap,
        shape: StrataShape,
        seed: u32,
    ) -> Result<(), RockTypesFull> {
        rock.make_room_for(&self.layers(shape, seed))
    }
}

/// The rock of an open stroke.
pub struct Strata {
    before: Heightmap,
    /// The ground with all the uplift so far and with no erosion.
    raised: Heightmap,
    /// The tiles that the uplift changed.
    tiles: BTreeSet<Key>,
    /// The line of a range.
    line: Option<RangeLine>,
    old: RockMap,
    set: LayerSet,
    /// The result of `StrataRock::belt_lift`.
    belt_lift: (f64, f64),
    /// The rock with the uplift so far and with no erosion.
    rock: RockMap,
    means: HashMap<Key, MeanGround>,
    shape: StrataShape,
    /// The brush radius in texels.
    radius: f64,
    seed: u32,
}

/// A set of a stroke: layers with the mean thickness in meters and the mean
/// hardness, from the top down. The seed changes both.
fn set(layers: &[(f64, f64)], seed: u32) -> LayerSet {
    let mut depth = 0.0;
    let last = layers.len() - 1;
    let layers = layers.iter().enumerate().map(|(k, &(thick, hard))| {
        let rnd = |part: u32| unit(hash(k as u32, part, 77, seed ^ SALT));
        depth += thick * (0.7 + 0.6 * rnd(0));
        let hard = (hard + 0.16 * (rnd(1) - 0.5)).clamp(0.0, 1.0);
        let bottom = if k == last { f64::MAX } else { depth };
        // Few hardnesses keep the table of the types short.
        (bottom, (hard * 20.0).round() / 20.0)
    });
    LayerSet {
        layers: layers.collect(),
    }
}

/// The plan with only the segments that can reach a tile.
fn near_tile(map: &Heightmap, plan: &RangePlan, (face, column, row): Key) -> RangePlan {
    let n = map.face_size();
    let at = |column: usize, row: usize| {
        let texel = |k: usize| k.min(n - 1);
        map.texel_dir(face, texel(column), texel(row))
    };
    let (x, y) = (column * TILE_SIZE, row * TILE_SIZE);
    let center = at(x + TILE_SIZE / 2, y + TILE_SIZE / 2);
    let ends = [0, TILE_SIZE - 1];
    let corners = ends.into_iter().flat_map(|i| ends.map(|j| (x + i, y + j)));
    let room = corners
        .map(|(x, y)| angle(center, at(x, y)))
        .fold(0.0, f64::max);
    RangePlan {
        line: plan.near(center, 1.01 * room),
        ..plan.clone()
    }
}

/// How much an uplift of a height in meters makes high mountains and not a
/// dome, from 0 to 1.
fn alpine(height: f64) -> f64 {
    smoothstep(ALPINE_M[0], ALPINE_M[1], height)
}

/// The layers of a shape. High mountains have less contrast than a dome.
fn automatic(shape: StrataShape, seed: u32) -> LayerSet {
    let mut set = match shape {
        StrataShape::Dome(_) => set(
            &[
                (420.0, 0.08),
                (330.0, 0.95),
                (620.0, 0.05),
                (420.0, 0.9),
                (520.0, 0.1),
                (0.0, 0.48),
            ],
            seed,
        ),
        StrataShape::Belt => set(
            &[
                (380.0, 0.08),
                (400.0, 0.92),
                (620.0, 0.08),
                (420.0, 0.92),
                (480.0, 0.12),
                (0.0, 0.62),
            ],
            seed,
        ),
    };
    if let StrataShape::Dome(full) = shape {
        let even = ALPINE_EVEN * alpine(full);
        for (_, hard) in &mut set.layers {
            *hard += even * (ALPINE_HARD - *hard);
            *hard = (*hard * 20.0).round() / 20.0;
        }
    }
    set
}

impl Strata {
    /// Starts a stroke on the ground `before`. `None`: the ground has no rock
    /// layers.
    pub fn new(
        before: Heightmap,
        shape: StrataShape,
        radius: f64,
        seed: u32,
        rock: StrataRock,
    ) -> Option<Strata> {
        let mut old = before.rock()?.clone();
        let set = rock.layers(shape, seed);
        if old.make_room_for(&set).is_err() {
            tracing::warn!("the list of the types of rock is full, so the stroke uses near types");
        }
        let mut raised = before.snapshot();
        raised.clear_changes();
        Some(Strata {
            raised,
            tiles: BTreeSet::new(),
            line: None,
            rock: old.for_layers(old.cell_size(), &set),
            radius: radius / FRAC_PI_2 * before.face_size() as f64,
            before,
            old,
            set,
            belt_lift: rock.belt_lift(),
            means: HashMap::new(),
            shape,
            seed,
        })
    }

    /// The rock that the erosion reads.
    pub fn rock(&self) -> &RockMap {
        &self.rock
    }

    /// Whether the stroke lays layers.
    pub fn lays(&self) -> bool {
        !self.set.layers.is_empty()
    }

    /// Raises the rock by the next stamps of an uplift.
    pub fn uplift(&mut self, stamps: &[Stamp]) {
        self.raised.uplift_all(stamps);
        self.raise(None);
    }

    /// Raises the rock by the range at the distances `u` along the line. Call
    /// it for each part of the line, in order. New points must not change the
    /// levels of the part.
    pub fn range(&mut self, line: &RangeLine, u: Range<f64>) {
        self.lay(&line.plan_between(u.clone()));
        let from = (u.start - BELT_BACK * line.spec().radius).max(0.0);
        self.raise(Some(&line.plan_between(from..u.end)));
        self.line = Some(line.clone());
    }

    /// Lays a range on the ground from before the stroke, as
    /// `Heightmap::range` does.
    fn lay(&mut self, plan: &RangePlan) {
        let before = &self.before;
        let rects = plan.rects.iter().enumerate();
        let rects: Vec<_> = rects.filter_map(|(face, r)| Some((face, (*r)?))).collect();
        self.raised.rewrite_tiles(&rects, |raised, face, tile| {
            let key = (face, tile.x0 / TILE_SIZE, tile.y0 / TILE_SIZE);
            let plan = near_tile(before, plan, key);
            let mut levels = Vec::new();
            raised.read_rect(face, tile, &mut levels);
            let Some(part) = plan.rects[face].and_then(|rect| rect.common(tile)) else {
                return levels;
            };
            for y in part.y0..part.y1 {
                for x in part.x0..part.x1 {
                    let start = before.get(face, x as i64, y as i64);
                    let dir = before.texel_dir(face, x, y);
                    let level = match plan.place(dir) {
                        LinePlace::Far => continue,
                        LinePlace::Off => start,
                        LinePlace::On(at) => plan.level(start, at, dir),
                    };
                    levels[(y - tile.y0) * (tile.x1 - tile.x0) + x - tile.x0] = level;
                }
            }
            levels
        });
    }

    /// Makes the mean ground of some tiles.
    fn add_means(&mut self, keys: &[Key]) {
        if !self.lays() {
            return;
        }
        for &key in keys {
            let (before, radius) = (&self.before, self.radius);
            self.means.entry(key).or_insert_with(|| {
                let n = before.face_size();
                let middle = |k: usize| (k * TILE_SIZE + TILE_SIZE / 2).min(n - 1);
                let center = before.texel_dir(key.0, middle(key.1), middle(key.2));
                let room = TILE_SIZE as f64 / 2.0 + 8.0;
                MeanGround::around(before, center, MEAN * radius, room)
            });
        }
    }

    /// Bends the rock of the tiles that the uplift changed after the last
    /// call. A range needs its plan.
    fn raise(&mut self, plan: Option<&RangePlan>) {
        let raised = &self.raised;
        let keys: Vec<Key> = raised.changed().map(|k| raised.tile_key(k)).collect();
        self.raised.clear_changes();
        self.tiles.extend(&keys);
        self.add_means(&keys);
        let plans = self.plans(plan, &keys);
        let mut rock = self.rock.clone();
        let header = rock.untouched();
        rock.set_folds(
            &self.old,
            &self.set,
            &keys,
            |key| (self.before.rock_ground(&header, key), None),
            |face, x, y| self.place(&plans, face, x, y),
        );
        self.rock = rock;
    }

    /// The rock after the stroke, for the ground `after`.
    pub fn finish(mut self, after: &Heightmap) -> RockMap {
        let n = after.face_size();
        // The erosion can reach a short distance past the uplift.
        let mut keys = BTreeSet::new();
        for &(face, column, row) in &self.tiles {
            let place = |k: usize, step: i64| {
                (k * TILE_SIZE) as i64 + step * TILE_SIZE as i64 + TILE_SIZE as i64 / 2
            };
            keys.extend((0..9i64).map(|k| {
                let (x, y) = (place(column, k % 3 - 1), place(row, k / 3 - 1));
                let (face, x, y) = texel_past(n, face, x, y);
                (face, x / TILE_SIZE, y / TILE_SIZE)
            }));
        }
        let keys = Vec::from_iter(keys);
        self.add_means(&keys);
        let line = self.line.as_ref();
        let plan = line.map(|line| line.plan_between(0.0..line.length()));
        let plans = self.plans(plan.as_ref(), &keys);
        let mut rock = self.old.for_layers(self.old.cell_size(), &self.set);
        let header = rock.untouched();
        rock.set_folds(
            &self.old,
            &self.set,
            &keys,
            |key| {
                let ground = |map: &Heightmap| map.rock_ground(&header, key);
                (ground(&self.before), Some(ground(after)))
            },
            |face, x, y| self.place(&plans, face, x, y),
        );
        rock
    }

    /// The plan of a range for each tile.
    fn plans(&self, plan: Option<&RangePlan>, keys: &[Key]) -> HashMap<Key, RangePlan> {
        let near = |plan| {
            let tile = |&key: &Key| (key, near_tile(&self.before, plan, key));
            keys.iter().map(tile).collect()
        };
        plan.filter(|_| self.lays()).map_or_else(HashMap::new, near)
    }

    /// The bend of the layers at a texel. `None`: the ground did not rise.
    fn place(
        &self,
        plans: &HashMap<Key, RangePlan>,
        face: usize,
        x: usize,
        y: usize,
    ) -> Option<FoldPlace> {
        let [old, new] = [&self.before, &self.raised].map(|map| map.get(face, x as i64, y as i64));
        if new <= old {
            return None;
        }
        let up = f64::from(new - old) * self.before.elevation().meters_per_level();
        let mut place = FoldPlace {
            top: 0.0,
            up: up as f32,
            part: 0.0,
            crack: 0.0,
        };
        if !self.lays() {
            return Some(place);
        }
        let dir = self.before.texel_dir(face, x, y);
        let key = (face, x / TILE_SIZE, y / TILE_SIZE);
        let mean = self.means.get(&key)?;
        let (lift, part) = match self.shape {
            StrataShape::Dome(full) => {
                let gain = (DOME_M / full.max(1.0)).max(1.0);
                let size = 0.45 * self.radius * FRAC_PI_2 / self.before.face_size() as f64;
                let rough = self.fractal(dir, size, 0x2f);
                let mut lift = gain * up * (1.0 + DOME_NOISE * rough);
                let alpine = alpine(full);
                if alpine > 0.0 {
                    // About the distance from the edge of the brush, in radii.
                    let part = (up / (1.2 * full.max(1.0))).min(1.0);
                    let inside = (1.0 - 2.0 * part).acos() / PI;
                    // The noise changes fast away from the edge and slowly
                    // along it, so the folds are long and follow the edge of
                    // the mountains.
                    let step = (inside + 0.3 * rough) / FOLD_GAP;
                    let long = 1.0 / (FOLD_LONG / 0.45 * size);
                    let turn = [1.0, 0.6, -0.8];
                    let place = [0, 1, 2].map(|k| dir[k] * long + turn[k] * 0.7 * step);
                    let fold = noise3x(place, self.seed ^ 0x3c);
                    let high = up
                        + inside * ALPINE_LIFT_M * (1.0 + DOME_NOISE * rough)
                        + smoothstep(0.1, 0.45, inside) * FOLD_M * fold;
                    lift += alpine * (high.max(0.0) - lift);
                }
                (lift, smoothstep(DOME_EDGE_M[0], DOME_EDGE_M[1], up))
            }
            StrataShape::Belt => {
                let (lift, part) = self.belt(plans.get(&key)?, dir)?;
                (up + lift, part)
            }
        };
        place.top = (mean.at(dir) + lift) as f32;
        place.part = part as f32;
        Some(place)
    }

    /// Noise from about -1 to 1 with features of `size` radians and smaller.
    fn fractal(&self, dir: V3, size: f64, salt: u32) -> f64 {
        let octave = |k: u32| {
            let part = f64::from(1 << k);
            noise3x(scale(dir, part / size), self.seed ^ (salt + k)) / part
        };
        (0..4).map(octave).sum()
    }

    /// The lift of the layers of a range above its ground in meters, and the
    /// part of the layers.
    fn belt(&self, plan: &RangePlan, dir: V3) -> Option<(f64, f64)> {
        let LinePlace::On(at) = plan.place(dir) else {
            return None;
        };
        let spacing = plan.range.spacing;
        let form = plan.form(at, dir);
        let ends = plan.taper(at) * at.flow;
        let noise = |size: f64, salt: u32| noise3(scale(dir, 1.0 / size), self.seed ^ salt);
        // The edge of the layers is not smooth, also at the ends of the belt.
        let edge = 0.5 + 0.5 * self.fractal(dir, 0.35 * plan.range.radius, 0x4d);
        let part = smoothstep(0.0, 0.12, form.envelope * ends - 0.1 * edge.max(0.0));
        let [a, b, _] = noise(0.6 * plan.range.radius, 0x71);
        let shift = CORE_SHIFT * a;
        let core = 1.0 - smoothstep(CORE[0] + shift, CORE[1] + shift, form.core);
        // The sheets are at the sides of the core.
        let (v, along) = plan.sheet(form.u, form.across);
        let t = (0.5 - v * form.side.signum()).clamp(0.0, 1.0);
        let texels = spacing / FRAC_PI_2 * self.before.face_size() as f64;
        let fine = smoothstep(SHEET_TEXELS[0], SHEET_TEXELS[1], texels);
        let [wave, ..] = noise(1.7 * spacing, 0x1b);
        let sheet = fine * along * SHEET_M * (1.0 - t) + WAVE_M * (0.6 * wave + 0.4 * b);
        let (high, low) = self.belt_lift;
        Some((ends * (high * core + low * sheet).max(0.0), part))
    }
}

#[cfg(test)]
mod tests;
