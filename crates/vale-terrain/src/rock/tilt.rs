//! How a stroke of the tilt brush lays and tilts the rock layers.

use super::column::LEAST_M;
use super::source::add_types;
use super::*;

/// One layer of a tilted set.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bed {
    /// The depth of the bottom below the middle of the set, in meters.
    pub bottom: f64,
    pub hardness: f64,
}

/// The hardness of a hard layer at its strongest, in its weak parts, and in a
/// crack, as parts of the way from `BASE` to its own hardness.
const STRENGTH: [f64; 3] = [1.0, 0.6, 0.15];
const BASE: f64 = 0.35;

/// The tilt at one place.
pub(crate) struct TiltPlace {
    /// The bottoms of the layers from the top down: the elevation in meters
    /// and the number of the layer.
    pub bottoms: Vec<(f64, usize)>,
    /// How far the layers from before the stroke go up, in meters.
    pub up: f64,
    /// The strength of the hard layers: a number of `STRENGTH`.
    pub weak: usize,
}

impl RockMap {
    /// This map with the tilt of a stroke in the tiles of `keys`. `ground`
    /// gives the `cell_ground` of a tile before the stroke and after it. The
    /// layers from before the stroke lie between 0 m and `high`, and the new
    /// layers are above and below them. Where `place` is `None`, the stroke
    /// only eroded the ground.
    pub(crate) fn tilted(
        &self,
        keys: &[Key],
        beds: &[Bed],
        high: u16,
        ground: impl Fn(Key) -> [Vec<u16>; 2] + Sync,
        place: impl Fn(usize, usize, usize, u16) -> Option<TiltPlace> + Sync,
    ) -> RockMap {
        let mut types = (*self.types).clone();
        let kinds: Vec<[u8; 3]> = (beds.iter())
            .map(|bed| {
                let hardness = STRENGTH.map(|part| {
                    let weak = BASE + part * (bed.hardness - BASE);
                    (bed.hardness.min(weak) * 20.0).round() / 20.0
                });
                add_types(&mut types, hardness)
            })
            .collect();
        let mut new = RockMap {
            types: Arc::new(types),
            ..self.clone()
        };
        new.edit(keys, |map, key| {
            let [before, after] = ground(key);
            let side = TILE_SIZE / map.cell;
            Some(map.rewritten(key, |at, column| {
                let [x, y] = [at % side, at / side].map(|k| k * map.cell + map.cell / 2);
                let (x, y) = (key.1 * TILE_SIZE + x, key.2 * TILE_SIZE + y);
                let (old, new) = (before[at], after[at]);
                if new == 0 {
                    column.pieces.clear();
                } else if let Some(place) = place(key.0, x, y, new) {
                    column.tilt(old, new, high, &kinds, &place);
                } else if new < old {
                    column.fit(old);
                    column.take_top(u32::from(old - new));
                } else if new > old {
                    column.fit(old);
                    column.add_top(PLAIN, new - old);
                } else {
                    return;
                }
                column.settle(LEAST_M);
            }))
        });
        new
    }
}

impl Column {
    /// Sets the rock of a cell whose ground goes from `before` to `ground`.
    fn tilt(&mut self, before: u16, ground: u16, high: u16, kinds: &[[u8; 3]], place: &TiltPlace) {
        let mut old: Vec<(f64, u8)> = Vec::new();
        if self.pieces.iter().any(|p| p.0 != PLAIN) {
            self.fit(before);
            // The top layer goes up to the highest ground, so the layers do
            // not follow the valleys.
            self.fit(high.max(before));
            let mut bottom = place.up + f64::from(high.max(before));
            old.push((bottom, PLAIN));
            for &(kind, thickness) in &self.pieces {
                bottom -= f64::from(thickness);
                old.push((bottom, kind));
            }
        }
        let bed = |z: f64| {
            let bottom = place.bottoms.iter().find(|bottom| bottom.0 < z);
            bottom.map_or(PLAIN, |bottom| kinds[bottom.1][place.weak])
        };
        let mut edges: Vec<f64> = (place.bottoms.iter().map(|bottom| bottom.0))
            .chain(old.iter().map(|o| o.0))
            .map(f64::round)
            .filter(|&z| z > 0.0 && z < f64::from(ground))
            .chain([0.0])
            .collect();
        edges.sort_by(|a, b| b.total_cmp(a));
        edges.dedup();
        self.pieces.clear();
        let mut above = f64::from(ground);
        for z in edges {
            let middle = 0.5 * (above + z);
            // The first old layer whose bottom is below the place holds it.
            let kept = (old.iter().position(|o| o.0 < middle))
                .filter(|&k| k > 0)
                .map(|k| old[k].1)
                .filter(|&kind| kind != PLAIN);
            self.add_bottom(kept.unwrap_or_else(|| bed(middle)), (above - z) as u16);
            above = z;
        }
    }
}
