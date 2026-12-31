//! The rock under the cells of an erosion.

use super::*;

/// The softest rock erodes this number of times as fast as the hardest.
const CONTRAST: f64 = 14.0;

/// The hardness of a type that erodes as fast as plain rock.
const EVEN: f64 = 0.3;

/// The rock at this height above and below a place sets its rate, in meters.
const BLEND_M: f64 = 90.0;

/// The most memory of the tiles that an erosion keeps, in bytes.
const KEEP_BYTES: usize = 64 << 20;

/// The tiles that are read at the same time.
const BATCH: usize = 32;

/// The cells of the erosion that are read at the same time.
const CELLS: usize = 1 << 18;

/// The 4 rock cells around a cell of the erosion.
#[derive(Clone, Copy, Default)]
struct Place {
    /// The first piece and the number of pieces of each rock cell.
    starts: [u32; 4],
    counts: [u8; 4],
    /// The part of the way to the next rock cell, along each axis.
    part: [f32; 2],
}

/// One of the 4 rock cells of a cell of the erosion.
#[derive(Clone, Copy)]
struct Sample {
    /// 4 times the cell of the erosion, plus the number of the sample.
    slot: u32,
    /// The rock cell in its tile.
    at: u16,
}

/// The rock under the cells of an erosion. It reads each cell one time.
#[derive(Clone)]
pub(crate) struct ErodeRock {
    map: RockMap,
    tiles: HashMap<Key, Arc<RockTile>>,
    places: Vec<Option<Place>>,
    /// The pieces of the rock cells: `EVEN` minus the hardness, and the
    /// thickness in meters. Thus plain rock has exactly 0.
    pieces: Vec<(f32, u16)>,
}

/// How fast rock of a hardness from 0 to 1 erodes. 1 is plain rock.
pub(crate) fn rate(hardness: f64) -> f64 {
    ((EVEN - hardness) * CONTRAST.ln()).exp()
}

impl ErodeRock {
    pub fn new(map: RockMap) -> ErodeRock {
        ErodeRock {
            map,
            tiles: HashMap::new(),
            places: Vec::new(),
            pieces: Vec::new(),
        }
    }

    pub fn map(&self) -> &RockMap {
        &self.map
    }

    /// The same rock for other cells. It keeps the tiles.
    pub fn moved(&self) -> ErodeRock {
        ErodeRock {
            tiles: self.tiles.clone(),
            ..ErodeRock::new(self.map.clone())
        }
    }

    /// Reads the rock of each cell with a weight. `dir` gives the direction
    /// of a cell.
    pub fn fill(&mut self, weights: &[f32], dir: impl Fn(usize) -> V3 + Sync) {
        if self.map.is_empty() {
            return;
        }
        self.places.resize(weights.len(), None);
        let new: Vec<usize> = (0..weights.len())
            .filter(|&i| weights[i] > 0.0 && self.places[i].is_none())
            .collect();
        for new in new.chunks(CELLS) {
            self.fill_cells(new, &dir);
        }
    }

    fn fill_cells(&mut self, new: &[usize], dir: &(impl Fn(usize) -> V3 + Sync)) {
        let around = par::cells(new.len(), |k| self.map.around(dir(new[k])));
        for (&i, (_, part)) in new.iter().zip(&around) {
            self.places[i] = Some(Place {
                part: *part,
                ..Place::default()
            });
        }
        let side = self.map.n.div_ceil(TILE_SIZE);
        let mut samples = vec![Vec::new(); FACES * side * side];
        for (&i, (cells, _)) in new.iter().zip(&around) {
            for (k, &((face, column, row), at)) in cells.iter().enumerate() {
                let slot = (4 * i + k) as u32;
                samples[(face * side + row) * side + column].push(Sample { slot, at });
            }
        }
        drop(around);
        let samples: Vec<(Key, Vec<Sample>)> = (samples.into_iter().enumerate())
            .map(|(k, samples)| ((k / (side * side), k % side, k / side % side), samples))
            .filter(|(key, samples)| !samples.is_empty() && self.map.tiles.contains_key(key))
            .collect();
        for batch in samples.chunks(BATCH) {
            let found = par::tasks(batch.len(), |k| {
                let (key, samples) = &batch[k];
                let tile = self.tiles.get(key).cloned();
                let tile = tile.or_else(|| self.map.read(*key).map(Arc::new));
                let tile = tile.expect("the tile has rock");
                let (starts, pieces) = self.columns(&tile, samples);
                (tile, starts, pieces)
            });
            for ((key, samples), (tile, starts, pieces)) in batch.iter().zip(found) {
                let first = self.pieces.len() as u32;
                self.pieces.extend(pieces);
                for (sample, start) in samples.iter().zip(starts) {
                    let (i, k) = (sample.slot as usize / 4, sample.slot as usize % 4);
                    let place = self.places[i].as_mut().expect("the cell is new");
                    place.starts[k] = first + start;
                    place.counts[k] = tile.pieces(sample.at.into()).len() as u8;
                }
                self.tiles.insert(*key, tile);
            }
            let bytes: usize = self.tiles.values().map(|tile| tile.memory_bytes()).sum();
            if bytes > KEEP_BYTES {
                self.tiles.clear();
            }
        }
    }

    /// The first piece of each sample, and the pieces. The samples of one
    /// rock cell share its pieces.
    fn columns(&self, tile: &RockTile, samples: &[Sample]) -> (Vec<u32>, Vec<(f32, u16)>) {
        let mut pieces = Vec::new();
        let mut starts = vec![u32::MAX; tile::cell_count(self.map.cell)];
        let first = |sample: &Sample| {
            let at = usize::from(sample.at);
            if starts[at] == u32::MAX {
                starts[at] = pieces.len() as u32;
                pieces.extend(tile.pieces(at).map(|(kind, thickness)| {
                    let hardness = self.map.types.get(&kind).copied().unwrap_or(EVEN);
                    ((EVEN - hardness) as f32, thickness)
                }));
            }
            starts[at]
        };
        (samples.iter().map(first).collect(), pieces)
    }

    /// How fast the ground of a cell erodes at a height in meters. 1 is plain
    /// rock. The ground at 0 m and below has no rock.
    pub fn factor(&self, i: usize, meters: f64) -> f64 {
        let Some(Some(place)) = self.places.get(i) else {
            return 1.0;
        };
        if meters <= 0.0 || place.counts == [0; 4] {
            return 1.0;
        }
        let [tx, ty] = place.part.map(f64::from);
        let weights = [
            (1.0 - tx) * (1.0 - ty),
            tx * (1.0 - ty),
            (1.0 - tx) * ty,
            tx * ty,
        ];
        let softness: f64 = (0..4)
            .map(|k| {
                let start = place.starts[k] as usize;
                let pieces = &self.pieces[start..start + usize::from(place.counts[k])];
                weights[k] * mean_softness(pieces, meters)
            })
            .sum();
        (softness * CONTRAST.ln()).exp()
    }
}

/// `EVEN` minus the mean hardness around a height, for pieces from the top
/// down. The top piece goes on above the ground, and the last one below 0 m.
fn mean_softness(pieces: &[(f32, u16)], meters: f64) -> f64 {
    let (high, low) = (meters + BLEND_M, meters - BLEND_M);
    let mut bottom: f64 = pieces.iter().map(|p| f64::from(p.1)).sum();
    let (mut sum, mut from) = (0.0, high);
    for (k, &(softness, thickness)) in pieces.iter().enumerate() {
        bottom -= f64::from(thickness);
        let to = if k + 1 == pieces.len() {
            low
        } else {
            bottom.max(low)
        };
        if to < from {
            sum += (from - to) * f64::from(softness);
            from = to;
        }
    }
    sum / (high - low)
}

impl RockMap {
    /// The tile and the number of each of the 4 cells around a direction,
    /// also across a face edge, and the part of the way between them.
    pub(super) fn around(&self, dir: V3) -> ([(Key, u16); 4], [f32; 2]) {
        let (n, cell) = (self.n as i64, self.cell as i64);
        let (face, a, b) = face_of(dir);
        let place = |a: f64| {
            let p = (warp(a) + 1.0) * 0.5 * n as f64 / cell as f64 - 0.5;
            (p.floor() as i64, (p - p.floor()) as f32)
        };
        let ((x, tx), (y, ty)) = (place(a), place(b));
        // The middle of the last cell can be past the face edge.
        let texel = |k: i64| match k * cell {
            first if (0..n).contains(&first) => (first + cell / 2).min(n - 1),
            first => first + cell / 2,
        };
        let at = |dx: i64, dy: i64| {
            let (face, x, y) = texel_past(self.n, face, texel(x + dx), texel(y + dy));
            let (key, at) = self.cell_of(face, x, y);
            (key, at as u16)
        };
        ([at(0, 0), at(1, 0), at(0, 1), at(1, 1)], [tx, ty])
    }
}
