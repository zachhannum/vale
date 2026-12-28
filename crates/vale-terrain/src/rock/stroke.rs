//! How a stroke and a new elevation range change the rock.

use super::source::{Source, add_types};
use super::*;
use crate::cube::Elevation;
use crate::heightmap::RangeMode;

/// How a stroke changes the rock under its ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RockRule {
    /// Ground that goes up gets new random layers at the bottom. Ground that
    /// goes down loses rock from the top.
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
            | Mode::Coastline => RockRule::Surface,
        }
    }
}

impl RockMap {
    /// Changes the rock after a stroke. `ground` gives the `cell_ground` of a
    /// tile before and after the stroke.
    pub(crate) fn end_stroke(
        &mut self,
        keys: &[Key],
        rule: RockRule,
        seed: u64,
        ground: impl Fn(Key) -> [Vec<u16>; 2] + Sync,
    ) {
        let mut types = (*self.types).clone();
        let new = (rule == RockRule::New).then(|| add_types(&mut types));
        let before = self.tiles.clone();
        self.edit(keys, |map, key| {
            if new.is_none() && !map.tiles.contains_key(&key) {
                return None;
            }
            let [old, now] = ground(key);
            if old == now {
                return None;
            }
            let mut source = new.map(|numbers| Source::new(seed, numbers, map.n, key));
            Some(map.rewritten(key, |at, column| {
                let (old, now) = (old[at], now[at]);
                if old == now {
                    return;
                }
                column.fit(old);
                let (up, down) = (now.saturating_sub(old), old.saturating_sub(now).into());
                match (rule, &mut source) {
                    (_, Some(source)) if up > 0 => {
                        let side = TILE_SIZE / map.cell;
                        let middle = |k: usize| (k as f64 + 0.5) * map.cell as f64;
                        column.lift(up, source, middle(at % side), middle(at / side));
                    }
                    (RockRule::Move, _) if up > 0 => column.add_bottom(PLAIN, up),
                    (RockRule::Move, _) => column.take_bottom(down),
                    _ if up > 0 => column.add_top(PLAIN, up),
                    _ => column.take_top(down),
                }
                column.settle();
            }))
        });
        if !Arc::ptr_eq(&before, &self.tiles) && types != *self.types {
            self.types = Arc::new(types);
        }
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
                column.settle();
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
