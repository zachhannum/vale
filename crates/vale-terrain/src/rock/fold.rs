//! How a stroke lays a set of rock layers, and bends the layers that are there.

use super::column::LEAST_M;
use super::source::add_types;
use super::*;

/// The layers that a stroke lays in plain rock, from the top down.
#[derive(Clone, Debug)]
pub(crate) struct LayerSet {
    /// The depth of the bottom of each layer in meters, and its hardness. The
    /// last layer has no bottom. With no layers, the stroke keeps the rock.
    pub layers: Vec<(f64, f64)>,
}

impl LayerSet {
    /// The layers of a set of the user or of the app.
    pub fn of(set: &RockSet) -> LayerSet {
        let mut depth = 0.0;
        let last = set.layers().len() - 1;
        let layers = set.layers().iter().enumerate().map(|(k, layer)| {
            depth += layer.thickness_m;
            (if k == last { f64::MAX } else { depth }, layer.hardness)
        });
        LayerSet {
            layers: layers.collect(),
        }
    }

    /// The hardness of each type that a stroke with the set can use.
    pub fn hardnesses(&self) -> Vec<f64> {
        if self.layers.is_empty() {
            return Vec::new();
        }
        (self.layers.iter().map(|layer| layer.1))
            .chain([WEAK_SOFT, WEAK_HARD])
            .collect()
    }

    /// The set of a stroke that lays no layers.
    pub fn none() -> LayerSet {
        LayerSet { layers: Vec::new() }
    }
}

/// The first layer of a set that comes in below layers from before the stroke.
/// A set of one layer gives that layer.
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
struct Kinds {
    layers: Vec<u8>,
    weak: Vec<u8>,
    cracked: u8,
}

impl Kinds {
    fn add(types: &mut BTreeMap<u8, f64>, set: &LayerSet) -> Kinds {
        if set.layers.is_empty() {
            return Kinds {
                layers: Vec::new(),
                weak: Vec::new(),
                cracked: PLAIN,
            };
        }
        let [soft, hard] = add_types(types, [WEAK_SOFT, WEAK_HARD]);
        let layers = set.layers.iter();
        Kinds {
            layers: (layers.clone())
                .map(|layer| add_types(types, [layer.1])[0])
                .collect(),
            weak: layers
                .map(|layer| if layer.1 > HARD { hard } else { soft })
                .collect(),
            cracked: hard,
        }
    }
}

impl RockMap {
    /// This map with the types of a set too. With cells of another size, the
    /// rock is plain.
    pub(crate) fn for_layers(&self, cell: usize, set: &LayerSet) -> RockMap {
        let mut types = (*self.types).clone();
        Kinds::add(&mut types, set);
        let header = RockMap {
            cell,
            types: Arc::new(types),
            ..self.untouched()
        };
        self.clone().with_header(&header)
    }

    /// Sets tiles to the rock of `old` with the folds of a stroke. This map
    /// comes from `for_layers` with `set`, and its cells can have another size than those
    /// of `old`. `ground` gives the `cell_ground` of a tile before the stroke
    /// and after it, or `None` while the stroke is at work. `place` gives the fold
    /// at a texel, or `None` where the stroke has no fold.
    pub(crate) fn set_folds(
        &mut self,
        old: &RockMap,
        set: &LayerSet,
        keys: &[Key],
        ground: impl Fn(Key) -> (Vec<u16>, Option<Vec<u16>>) + Sync,
        place: impl Fn(usize, usize, usize) -> Option<FoldPlace> + Sync,
    ) {
        let kinds = Kinds::add(&mut (*self.types).clone(), set);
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
                    map.fold(&mut column, before[at], place, set, &kinds);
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
        set: &LayerSet,
        kinds: &Kinds,
    ) {
        let plain = column.pieces.iter().all(|p| p.0 == PLAIN);
        let lays = !set.layers.is_empty() && place.part >= LEAST_PART;
        let own = plain && lays;
        let layers = if place.part < FULL_PART {
            &kinds.weak
        } else {
            &kinds.layers
        };
        if own {
            column.pieces.clear();
            add_layers(column, set, layers, 0, f64::from(place.top));
        } else if !plain {
            column.fit(ground);
            let up = place.up.round();
            let deep = (column.pieces.last()).is_some_and(|p| p.0 == PLAIN && p.1 >= THICK_PLAIN_M);
            if up >= 0.0 && (deep && lays || set.layers.is_empty()) {
                // The new layers fill this rock below.
                column.add_bottom(PLAIN, up as u16);
            } else if up >= 0.0 {
                let first = BELOW.min(set.layers.len() - 1);
                add_layers(column, set, &kinds.layers, first, f64::from(up));
            } else {
                let top = column.pieces[0].0;
                column.take_bottom(-up as u32);
                if column.pieces.is_empty() {
                    column.add_top(top, 1);
                }
            }
            if lays {
                fill_plain(column, set, layers, f64::from(place.top));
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
fn fill_plain(column: &mut Column, set: &LayerSet, kinds: &[u8], top: f64) {
    let old = std::mem::take(&mut column.pieces);
    let mut above: u32 = old.iter().map(|p| u32::from(p.1)).sum();
    for (kind, thickness) in old {
        let end = above - u32::from(thickness);
        if kind == PLAIN && thickness >= THICK_PLAIN_M {
            for (&kind, layer) in kinds.iter().zip(&set.layers) {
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
fn add_layers(column: &mut Column, set: &LayerSet, kinds: &[u8], first: usize, elevation: f64) {
    let start = if first == 0 {
        0.0
    } else {
        set.layers[first - 1].0
    };
    let mut above = elevation.round();
    if above < 1.0 {
        // Only the top layer reaches the ground.
        if column.pieces.is_empty() {
            column.add_bottom(kinds[first], 1);
        }
        return;
    }
    for (&kind, layer) in kinds.iter().zip(&set.layers).skip(first) {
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
        let set = LayerSet::of(&RockSet::default());
        let mut map = RockMap::new(512, 1).for_layers(1, &set);
        let kinds = Kinds::add(&mut (*map.types).clone(), &set);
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
        map.fold(&mut column, ground, place, &set, &kinds);
        let sum: u16 = column.pieces.iter().map(|p| p.1).sum();
        assert_eq!(sum, ground + 1000);
        (column.pieces, kinds)
    }

    #[test]
    fn thick_plain_rock_gets_new_layers_around_the_older_ones() {
        let (pieces, kinds) = folded(&[(PLAIN, 700), (OLD, 200), (PLAIN, 600)]);
        let [a, b, c, d, e, ..] = kinds.layers[..] else {
            panic!("the set of the folds has 8 layers");
        };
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
