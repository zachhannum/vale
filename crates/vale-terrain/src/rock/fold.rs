//! How a stroke of the folds brush bends the rock layers.

use super::column::LEAST_M;
use super::source::add_types;
use super::*;

/// The layers that a stroke lays in plain rock, from the top down: the depth
/// of the bottom in meters, and the hardness. The last layer has no bottom.
/// Hard layers and soft layers alternate.
const LAYERS: [(f64, f64); 8] = [
    (260.0, 0.05),
    (600.0, 0.95),
    (1150.0, 0.15),
    (1480.0, 1.0),
    (2150.0, 0.0),
    (2500.0, 0.88),
    (3300.0, 0.1),
    (f64::MAX, 1.0),
];

/// The first of `LAYERS` that comes in below layers from before the stroke.
const BELOW: usize = 1;

/// The hardness of hard rock in a crack, and near the edge of the belt.
const WEAK_HARD: f64 = 0.4;
/// The hardness of soft rock near the edge of the belt.
const WEAK_SOFT: f64 = 0.2;

/// The hardness between the soft types and the hard types.
const HARD: f64 = 0.5;

/// With less than this part of the layers, plain rock stays plain, and with
/// less than `FULL_PART`, the new layers are weak.
const LEAST_PART: f32 = 0.15;
const FULL_PART: f32 = 0.5;

/// The fold at one place.
#[derive(Clone, Copy)]
pub(crate) struct FoldPlace {
    /// The elevation of the top of the new layers, in meters.
    pub top: f32,
    /// How far the layers from before the stroke go up, in meters.
    pub up: f32,
    /// The part of the new layers in plain rock, from 0 to 1.
    pub part: f32,
    /// The part of a crack, from 0 to 1.
    pub crack: f32,
}

/// The types of a stroke in the table of the rock.
#[derive(Clone, Copy)]
struct Kinds {
    layers: [u8; LAYERS.len()],
    weak: [u8; LAYERS.len()],
    cracked: u8,
}

impl Kinds {
    fn add(types: &mut BTreeMap<u8, f64>) -> Kinds {
        let [soft, hard] = add_types(types, [WEAK_SOFT, WEAK_HARD]);
        Kinds {
            layers: add_types(types, LAYERS.map(|layer| layer.1)),
            weak: LAYERS.map(|layer| if layer.1 > HARD { hard } else { soft }),
            cracked: hard,
        }
    }
}

impl RockMap {
    /// This map with the types of a folds stroke too. With cells of another
    /// size, the rock is plain.
    pub(crate) fn for_folds(&self, cell: usize) -> RockMap {
        let mut types = (*self.types).clone();
        Kinds::add(&mut types);
        let header = RockMap {
            cell,
            types: Arc::new(types),
            ..self.untouched()
        };
        self.clone().with_header(&header)
    }

    /// Sets tiles to the rock of `old` with the folds of a stroke. This map
    /// comes from `for_folds`, and its cells can have another size than those
    /// of `old`. `ground` gives the `cell_ground` of a tile before the stroke
    /// and after it, or `None` while the stroke is at work. `place` gives the fold
    /// at a texel, or `None` where the stroke has no fold. With `replace`, the
    /// stroke lays its own layers everywhere.
    pub(crate) fn set_folds(
        &mut self,
        old: &RockMap,
        keys: &[Key],
        replace: bool,
        ground: impl Fn(Key) -> (Vec<u16>, Option<Vec<u16>>) + Sync,
        place: impl Fn(usize, usize, usize) -> Option<FoldPlace> + Sync,
    ) {
        let kinds = Kinds::add(&mut (*self.types).clone());
        self.edit(keys, |map, key| {
            let (before, after) = ground(key);
            let tile = old.read(key);
            let mut new = TileWriter::new(map.cell);
            let mut column = Column::default();
            let side = TILE_SIZE / map.cell;
            for at in 0..tile::cell_count(map.cell) {
                let texel = [at % side, at / side].map(|k| k * map.cell + map.cell / 2);
                column.pieces.clear();
                if let Some(tile) = &tile {
                    let [x, y] = texel.map(|k| k / old.cell);
                    let pieces = tile.pieces(y * (TILE_SIZE / old.cell) + x);
                    column.pieces.extend(pieces);
                }
                let [x, y] = [key.1, key.2].map(|k| k * TILE_SIZE);
                let place = place(key.0, x + texel[0], y + texel[1]);
                if let Some(place) = place {
                    map.fold(&mut column, before[at], place, &kinds, replace);
                }
                if let Some(after) = &after {
                    column.end_fold(before[at], after[at], place.is_some());
                }
                new.push(&column.pieces);
            }
            Some(new.finish())
        });
    }

    /// Folds the rock of a cell with the ground `ground`. The rock can then be
    /// higher or lower than the ground.
    fn fold(
        &self,
        column: &mut Column,
        ground: u16,
        place: FoldPlace,
        kinds: &Kinds,
        replace: bool,
    ) {
        let plain = column.pieces.iter().all(|p| p.0 == PLAIN);
        let own = (plain && place.part >= LEAST_PART) || (replace && place.part >= FULL_PART);
        if own {
            column.pieces.clear();
            let layers = if place.part < FULL_PART {
                &kinds.weak
            } else {
                &kinds.layers
            };
            add_layers(column, layers, 0, f64::from(place.top));
        } else if !plain {
            column.fit(ground);
            let up = place.up.round();
            if up >= 0.0 {
                add_layers(column, &kinds.layers, BELOW, f64::from(up));
            } else {
                let top = column.pieces[0].0;
                column.take_bottom(-up as u32);
                if column.pieces.is_empty() {
                    column.add_top(top, 1);
                }
            }
        }
        if place.crack >= 0.5 && (own || !plain) {
            for piece in &mut column.pieces {
                if self.types.get(&piece.0).is_some_and(|&h| h > HARD) {
                    piece.0 = kinds.cracked;
                }
            }
        }
        column.settle(LEAST_M);
    }
}

/// Adds the layers from number `first` on at the bottom, from an elevation
/// down to 0 m. The top of the first one is at the elevation.
fn add_layers(column: &mut Column, kinds: &[u8], first: usize, elevation: f64) {
    let start = if first == 0 { 0.0 } else { LAYERS[first - 1].0 };
    let mut above = elevation.round();
    if above < 1.0 {
        // Only the top layer reaches the ground.
        if column.pieces.is_empty() {
            column.add_bottom(kinds[first], 1);
        }
        return;
    }
    for (&kind, layer) in kinds.iter().zip(&LAYERS).skip(first) {
        let bottom = (elevation - (layer.0 - start)).round().max(0.0);
        column.add_bottom(kind, (above - bottom).min(f64::from(u16::MAX)) as u16);
        above = bottom;
        if above <= 0.0 {
            break;
        }
    }
}

impl Column {
    /// Fits the rock to the ground after a folds stroke. Outside the folds,
    /// the stroke only eroded the ground.
    fn end_fold(&mut self, before: u16, after: u16, folded: bool) {
        if after == 0 {
            self.pieces.clear();
        } else if self.pieces.is_empty() || (!folded && before == after) {
            return;
        } else if folded || after < before {
            self.fit(after);
        } else {
            self.add_top(PLAIN, after - before);
        }
        self.settle(LEAST_M);
    }
}
