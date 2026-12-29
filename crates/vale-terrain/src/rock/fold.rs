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

/// In a cell with older layers, plain rock at least this thick gets the new
/// layers, in meters. Thinner plain rock stays as a layer of its own.
const THICK_PLAIN_M: u16 = 2 * LEAST_M;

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
    /// at a texel, or `None` where the stroke has no fold.
    pub(crate) fn set_folds(
        &mut self,
        old: &RockMap,
        keys: &[Key],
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
                    map.fold(&mut column, before[at], place, &kinds);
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
    fn fold(&self, column: &mut Column, ground: u16, place: FoldPlace, kinds: &Kinds) {
        let plain = column.pieces.iter().all(|p| p.0 == PLAIN);
        let own = plain && place.part >= LEAST_PART;
        let layers = if place.part < FULL_PART {
            &kinds.weak
        } else {
            &kinds.layers
        };
        if own {
            column.pieces.clear();
            add_layers(column, layers, 0, f64::from(place.top));
        } else if !plain {
            column.fit(ground);
            let up = place.up.round();
            let deep = (column.pieces.last()).is_some_and(|p| p.0 == PLAIN && p.1 >= THICK_PLAIN_M);
            if up >= 0.0 && deep && place.part >= LEAST_PART {
                // The new layers fill this rock below.
                column.add_bottom(PLAIN, up as u16);
            } else if up >= 0.0 {
                add_layers(column, &kinds.layers, BELOW, f64::from(up));
            } else {
                let top = column.pieces[0].0;
                column.take_bottom(-up as u32);
                if column.pieces.is_empty() {
                    column.add_top(top, 1);
                }
            }
            if place.part >= LEAST_PART {
                fill_plain(column, layers, f64::from(place.top));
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

/// Puts the layers of a stroke in the thick plain rock of a column that has
/// older layers. The top of the first new layer is at the elevation `top`, as
/// in a cell with only plain rock, so the new layers go on around the older
/// ones.
fn fill_plain(column: &mut Column, kinds: &[u8], top: f64) {
    let old = std::mem::take(&mut column.pieces);
    let mut above: u32 = old.iter().map(|p| u32::from(p.1)).sum();
    for (kind, thickness) in old {
        let end = above - u32::from(thickness);
        if kind == PLAIN && thickness >= THICK_PLAIN_M {
            for (&kind, layer) in kinds.iter().zip(&LAYERS) {
                let bottom = (top - layer.0)
                    .round()
                    .clamp(f64::from(end), f64::from(above)) as u32;
                column.add_bottom(kind, (above - bottom) as u16);
                above = bottom;
            }
        } else {
            column.add_bottom(kind, thickness);
        }
        above = end;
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

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: u8 = 200;

    /// The column of a cell after a fold that lifts it by 1000 m. The ground
    /// is the sum of the pieces.
    fn folded(pieces: &[(u8, u16)]) -> (Vec<(u8, u16)>, Kinds) {
        let mut map = RockMap::new(512, 1).for_folds(1);
        let kinds = Kinds::add(&mut (*map.types).clone());
        Arc::make_mut(&mut map.types).insert(OLD, 0.5);
        let ground = pieces.iter().map(|p| p.1).sum();
        let mut column = Column {
            pieces: pieces.to_vec(),
        };
        let place = FoldPlace {
            top: f32::from(ground) + 1000.0,
            up: 1000.0,
            part: 1.0,
            crack: 0.0,
        };
        map.fold(&mut column, ground, place, &kinds);
        let sum: u16 = column.pieces.iter().map(|p| p.1).sum();
        assert_eq!(sum, ground + 1000);
        (column.pieces, kinds)
    }

    #[test]
    fn thick_plain_rock_gets_new_layers_around_the_older_ones() {
        let (pieces, kinds) = folded(&[(PLAIN, 700), (OLD, 200), (PLAIN, 600)]);
        let [a, b, c, d, e, ..] = kinds.layers;
        // The new layers have the elevations of a cell with plain rock.
        let expected = [
            (a, 260),
            (b, 340),
            (c, 100),
            (OLD, 200),
            (c, 250),
            (d, 330),
            (e, 670),
            (kinds.layers[5], 350),
        ];
        assert_eq!(pieces, expected);
    }

    #[test]
    fn thin_plain_rock_and_older_layers_stay() {
        let (pieces, _) = folded(&[(PLAIN, THICK_PLAIN_M - 1), (OLD, 900)]);
        assert_eq!(pieces[..2], [(PLAIN, THICK_PLAIN_M - 1), (OLD, 900)]);
    }
}
