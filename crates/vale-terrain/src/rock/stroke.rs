//! How a stroke and a new elevation range change the rock.

use super::column::LEAST_M;
use super::lift::Lift;
use super::source::{Source, add_types};
use super::*;
use crate::cube::Elevation;
use crate::heightmap::RangeMode;

/// How far the lift of `RockRule::New` spreads from the rise of the ground, in
/// km on the ground.
pub const ROCK_LIFT_KM: f64 = 20.0;

/// The hardness between the soft types and the hard types.
const HARD: f64 = 0.5;

/// How a stroke changes the rock under its ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RockRule {
    /// The rock goes up by a smooth form of the rise of the ground, with new
    /// random layers at the bottom. The rock above the ground then goes away.
    New,
    /// The layers move with the ground. Ground that goes up gets plain rock
    /// at the bottom, and ground that goes down loses rock from the bottom.
    #[default]
    Move,
    /// The layers keep their elevations. Ground that goes up gets plain rock
    /// on top, and ground that goes down loses rock from the top.
    Surface,
}

impl Mode {
    /// How a stroke of the mode changes the rock.
    pub fn rock_rule(self) -> RockRule {
        match self {
            Mode::Uplift
            | Mode::Range
            | Mode::Mountains
            | Mode::Basin
            | Mode::Island
            | Mode::IslandChain
            | Mode::Compress
            | Mode::Margin
            | Mode::OceanRidge
            | Mode::AbyssalHills
            | Mode::Trench
            | Mode::Plateau
            | Mode::Scarp
            | Mode::Seamounts
            | Mode::Hotspot => RockRule::New,
            Mode::Raise | Mode::Lower | Mode::Warp | Mode::Push => RockRule::Move,
            Mode::Smooth
            | Mode::Flatten
            | Mode::Paint
            | Mode::Terrace
            | Mode::Shape
            | Mode::Carve
            | Mode::Ridge
            | Mode::Deposit
            | Mode::Erode
            | Mode::Weather
            | Mode::Noise
            | Mode::Coastline
            // A folds stroke and a tilt set their rock, so the rule has no
            // effect.
            | Mode::Folds
            | Mode::Tilt => RockRule::Surface,
        }
    }
}

impl RockMap {
    /// Changes the rock after a stroke. `ground` gives the `cell_ground` of a
    /// tile before and after the stroke. `reach` is `ROCK_LIFT_KM` as an angle,
    /// in radians.
    pub(crate) fn end_stroke(
        &mut self,
        keys: &[Key],
        rule: RockRule,
        (seed, reach): (u64, f64),
        ground: impl Fn(Key) -> [Vec<u16>; 2] + Sync,
    ) {
        if rule == RockRule::New {
            return self.add_layers(keys, seed, reach, ground);
        }
        self.edit(keys, |map, key| {
            if !map.tiles.contains_key(&key) {
                return None;
            }
            let [old, now] = ground(key);
            if old == now {
                return None;
            }
            Some(map.rewritten(key, |at, column| {
                let (old, now) = (old[at], now[at]);
                if old == now {
                    return;
                }
                column.fit(old);
                let (up, down) = (now.saturating_sub(old), old.saturating_sub(now).into());
                match rule {
                    RockRule::Move if up > 0 => column.add_bottom(PLAIN, up),
                    RockRule::Move => column.take_bottom(down),
                    _ if up > 0 => column.add_top(PLAIN, up),
                    _ => column.take_top(down),
                }
                column.settle(LEAST_M);
            }))
        });
    }

    /// Changes the rock by `RockRule::New`.
    fn add_layers(
        &mut self,
        keys: &[Key],
        seed: u64,
        reach: f64,
        ground: impl Fn(Key) -> [Vec<u16>; 2] + Sync,
    ) {
        let map = &*self;
        let found = par::tasks(keys.len(), |k| {
            let [old, now] = ground(keys[k]);
            let rise: Vec<u16> = (old.iter().zip(&now))
                .map(|(old, now)| now.saturating_sub(*old))
                .collect();
            let above = map.hard_above(keys[k], &rise);
            (
                rise.iter().any(|&up| up > 0).then_some((keys[k], rise)),
                above,
            )
        });
        // The first new layer contrasts with most of the rock above it.
        let [soft, hard] = (found.iter()).fold([0, 0], |sum, (_, above)| {
            [sum[0] + above[0], sum[1] + above[1]]
        });
        let first_hard = (soft + hard > 0).then_some(soft >= hard);
        let lift = Lift::new(
            map,
            reach,
            found.into_iter().filter_map(|(rise, _)| rise).collect(),
        );
        let mut keys: Vec<Key> = keys.iter().copied().chain(lift.keys()).collect();
        keys.sort_unstable();
        keys.dedup();
        let mut types = (*self.types).clone();
        let numbers = add_types(&mut types, NEW_HARDNESS);
        let before = self.tiles.clone();
        self.edit(&keys, |map, key| {
            let [old, now] = ground(key);
            let mut source = Source::new((seed, first_hard), numbers, map.n, key);
            Some(map.rewritten(key, |at, column| {
                let (old, now) = (old[at], now[at]);
                if now == 0 {
                    column.pieces.clear();
                    return;
                }
                let side = TILE_SIZE / map.cell;
                let [x, y] = [at % side, at / side].map(|k| (k as f64 + 0.5) * map.cell as f64);
                let up = lift.at(key, x, y).max(now.saturating_sub(old));
                if up == 0 && old == now {
                    return;
                }
                column.fit(old);
                column.lift(up, &mut source, x, y);
                column.take_top(u32::from(old) + u32::from(up) - u32::from(now));
                column.settle(LEAST_M);
            }))
        });
        if !Arc::ptr_eq(&before, &self.tiles) && types != *self.types {
            self.types = Arc::new(types);
        }
    }

    /// The rises of the cells of a tile with soft rock at the bottom, and of
    /// those with hard rock there, in two sums.
    fn hard_above(&self, key: Key, rise: &[u16]) -> [u64; 2] {
        let mut sums = [0; 2];
        if let Some(tile) = self.read(key) {
            for (at, &up) in rise.iter().enumerate() {
                let bottom = tile.pieces(at).last();
                if let Some(hardness) = bottom.and_then(|p| self.types.get(&p.0)) {
                    sums[usize::from(*hardness > HARD)] += u64::from(up);
                }
            }
        }
        sums
    }

    /// Changes the rock for new elevations. With `RangeMode::Stretch`, the
    /// layers scale with the ground. `ground` gives the `cell_ground` of a
    /// tile before and after the change.
    pub(crate) fn set_range(
        &mut self,
        mode: RangeMode,
        ground: impl Fn(Key) -> [Vec<u16>; 2] + Sync,
    ) {
        self.edit(&self.tiles(), |map, key| {
            let [old, now] = ground(key);
            Some(map.rewritten(key, |at, column| {
                if column.pieces.is_empty() || old[at] == now[at] {
                    return;
                }
                match mode {
                    RangeMode::Keep => column.fit(now[at]),
                    RangeMode::Stretch => column.scale(old[at], now[at]),
                }
                column.settle(0);
            }))
        });
    }
}

/// The ground of each cell of a tile in whole meters: the mean of its texels,
/// rounded down, or 0 below sea level and past the face edge. `levels` are the
/// texels of the tile, or `None` if all are at `base`. The result depends only
/// on the texels, so the changes of many strokes in one direction add up to
/// the change of one.
pub(crate) fn cell_ground(
    rock: &RockMap,
    (_, column, row): Key,
    levels: Option<&[u16]>,
    base: u16,
    elevation: Elevation,
) -> Vec<u16> {
    let cell = rock.cell;
    let [width, height] = [column, row].map(|k| (rock.n - k * TILE_SIZE).min(TILE_SIZE));
    let mut ground = Vec::with_capacity(tile::cell_count(cell));
    for y0 in (0..TILE_SIZE).step_by(cell) {
        for x0 in (0..TILE_SIZE).step_by(cell) {
            let (xs, ys) = (x0..(x0 + cell).min(width), y0..(y0 + cell).min(height));
            let count = xs.len() * ys.len();
            if count == 0 {
                ground.push(0);
                continue;
            }
            let sum: u32 = match levels {
                Some(levels) => ys
                    .map(|y| {
                        let row = &levels[y * TILE_SIZE..][xs.clone()];
                        row.iter().map(|&l| u32::from(l)).sum::<u32>()
                    })
                    .sum(),
                None => u32::from(base) * count as u32,
            };
            let level = f64::from(sum) / count as f64;
            let meters = elevation.min + level / 65535.0 * (elevation.max - elevation.min);
            ground.push(meters.max(0.0) as u16);
        }
    }
    ground
}
