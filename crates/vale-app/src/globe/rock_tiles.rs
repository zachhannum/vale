//! The tiles of the rock overlay: the colors of the rock at the surface, in
//! the tiles of `vtiles.rs`.
//!
//! Each type of rock has the color of its hardness. Plain rock and the sea
//! have no color. A coarse tile has the mean color of the cells in each of its
//! texels. A fine tile has smooth edges between the types.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use vale_terrain::{RockMap, TILE_SIZE};

use super::vtiles::{MAX_LEVEL, Resident, TILE, TILE_PX, TileKey};

/// The opacity of the overlay.
const OPACITY: f64 = 0.72;

/// The color of a hardness: soft rock is light and warm, and hard rock is
/// dark and cold.
const RAMP: [(f64, [f64; 3]); 9] = [
    (0.0, [255.0, 238.0, 140.0]),
    (0.1, [250.0, 196.0, 84.0]),
    (0.2, [232.0, 134.0, 62.0]),
    (0.3, [190.0, 122.0, 104.0]),
    (0.5, [128.0, 160.0, 160.0]),
    (0.75, [62.0, 170.0, 190.0]),
    (0.85, [48.0, 116.0, 196.0]),
    (0.93, [66.0, 72.0, 168.0]),
    (1.0, [92.0, 34.0, 122.0]),
];

/// The levels that are finer than the rock cells. They have the smooth edges.
const FINER_LEVELS: u8 = 2;

/// The side of the mean colors of a tile of the heightmap that stay in the
/// memory.
const KEPT_SIDE: usize = 32;

/// The face, the column, and the row of a tile of the heightmap.
type MapTile = (usize, usize, usize);
/// The mean colors of a tile of the heightmap. `None`: it has no color.
type Colors = Option<Arc<Vec<[u8; 4]>>>;

/// The count of the changes of the rock that the app showed.
static CHANGES: AtomicU64 = AtomicU64::new(1);

fn next_change() -> u64 {
    CHANGES.fetch_add(1, Ordering::Relaxed)
}

/// The color of a hardness.
fn rgb(hardness: f64) -> [f64; 3] {
    let next = RAMP.iter().position(|stop| stop.0 >= hardness);
    let next = next.unwrap_or(RAMP.len() - 1).max(1);
    let ((from, low), (to, high)) = (RAMP[next - 1], RAMP[next]);
    let part = ((hardness - from) / (to - from)).clamp(0.0, 1.0);
    [0, 1, 2].map(|k| low[k] + (high[k] - low[k]) * part)
}

/// The opaque color of a hardness, for a picture of the rock with no ground
/// below the color.
pub fn solid_color(hardness: f64) -> [u8; 3] {
    rgb(hardness).map(|c| c.round() as u8)
}

/// The color of a hardness, multiplied by the opacity.
fn color(hardness: f64) -> [u8; 4] {
    let [r, g, b] = rgb(hardness);
    [r, g, b, 255.0].map(|c| (c * OPACITY).round() as u8)
}

/// The rock overlay of the view.
pub(super) struct RockTiles {
    rock: Arc<RockMap>,
    colors: Arc<[[u8; 4]; 256]>,
    kept: Arc<Mutex<HashMap<MapTile, Colors>>>,
    /// The number of the last change of the whole rock.
    all: u64,
    /// The number of the last change of each tile that changed after `all`.
    changed: HashMap<TileKey, u64>,
    /// The number of the last change.
    last: u64,
    pub tiles: HashMap<TileKey, Resident>,
    /// The tiles that wait for a worker or that a worker renders.
    pub pending: std::collections::HashSet<TileKey>,
    /// The tiles that the view needs, in the order of their render.
    pub wanted: Vec<TileKey>,
    /// The level of the view in the page table on the GPU.
    pub level: Option<u8>,
}

/// The colors of the types of the rock. Type 0 is plain rock.
fn colors(rock: &RockMap) -> Arc<[[u8; 4]; 256]> {
    let mut out = [[0; 4]; 256];
    for (&number, &hardness) in rock.types() {
        out[usize::from(number)] = color(hardness);
    }
    Arc::new(out)
}

impl RockTiles {
    pub fn new(rock: RockMap) -> RockTiles {
        let change = next_change();
        RockTiles {
            colors: colors(&rock),
            rock: Arc::new(rock),
            kept: Arc::default(),
            all: change,
            changed: HashMap::new(),
            last: change,
            tiles: HashMap::new(),
            pending: Default::default(),
            wanted: Vec::new(),
            level: None,
        }
    }

    /// Takes the rock of this frame. The tiles with a change render again.
    pub fn follow(&mut self, rock: RockMap) {
        // A stroke can add types, and an undo can remove them. The other types
        // keep their colors.
        let known = |(number, hardness): (&u8, &f64)| {
            (rock.types().get(number)).is_none_or(|now| now == hardness)
        };
        let same = (rock.face_size(), rock.cell_size())
            == (self.rock.face_size(), self.rock.cell_size())
            && self.rock.types().iter().all(known);
        let changed = same.then(|| rock.changed_tiles(&self.rock));
        if changed.as_ref().is_some_and(Vec::is_empty) {
            return;
        }
        self.last = next_change();
        if rock.types() != self.rock.types() {
            self.colors = colors(&rock);
        }
        self.rock = Arc::new(rock);
        // A worker with the old rock keeps the old colors.
        let mut kept = HashMap::new();
        match changed {
            Some(changed) => {
                kept.clone_from(&self.kept.lock().unwrap_or_else(PoisonError::into_inner));
                for tile in changed {
                    kept.remove(&tile);
                    for key in self.tiles_over(tile) {
                        self.changed.insert(key, self.last);
                    }
                }
            }
            None => {
                self.all = self.last;
                self.changed.clear();
            }
        }
        self.kept = Arc::new(Mutex::new(kept));
    }

    /// The finest level.
    pub fn max_level(&self) -> u8 {
        let cells = self.rock.face_size().div_ceil(self.rock.cell_size());
        let own = cells.div_ceil(TILE).next_power_of_two().ilog2() as u8;
        (own + FINER_LEVELS).min(MAX_LEVEL)
    }

    /// The tiles of each level that read a tile of the heightmap.
    fn tiles_over(&self, (face, column, row): MapTile) -> Vec<TileKey> {
        let n = self.rock.face_size() as f64;
        let mut out = Vec::new();
        for level in 0..=self.max_level() {
            let side = 1u32 << level;
            let width = n / f64::from(side);
            // A tile reads the cell next to it, and it has a gutter.
            let margin = self.rock.cell_size() as f64 + width / TILE as f64;
            let span = |at: usize| {
                let from = (at * TILE_SIZE) as f64 - margin;
                let to = ((at + 1) * TILE_SIZE) as f64 + margin;
                (from / width).max(0.0) as u32..=((to / width) as u32).min(side - 1)
            };
            for row in span(row) {
                out.extend(span(column).map(|col| TileKey {
                    face: face as u8,
                    level,
                    col,
                    row,
                }));
            }
        }
        out
    }

    /// The work for the tiles that the view needs, and that are not there or
    /// show old rock. A tile has one worker at a time.
    pub fn missing(&mut self) -> Vec<RockWork> {
        let mut out = Vec::new();
        for &key in &self.wanted {
            let change = self.changed.get(&key).copied().unwrap_or(self.all);
            let shown = self.tiles.get(&key).map_or(0, |tile| tile.generation);
            if shown < change && self.pending.insert(key) {
                out.push(RockWork {
                    key,
                    change: self.last,
                    rock: Arc::clone(&self.rock),
                    colors: Arc::clone(&self.colors),
                    kept: Arc::clone(&self.kept),
                });
            }
        }
        out
    }
}

/// The render of one tile.
pub(super) struct RockWork {
    pub key: TileKey,
    pub change: u64,
    rock: Arc<RockMap>,
    colors: Arc<[[u8; 4]; 256]>,
    kept: Arc<Mutex<HashMap<MapTile, Colors>>>,
}

impl RockWork {
    /// The picture of the tile: `TILE_PX` squared premultiplied RGBA8 texels.
    pub fn render(&self) -> Vec<u8> {
        let n = self.rock.face_size() as f64;
        // The texels of the heightmap along one texel of the tile.
        let step = n / (TILE << self.key.level) as f64;
        // The middle of each texel in the heightmap, along x and along y. The
        // gutter is one texel wide.
        let places = |at: u32| -> Vec<f64> {
            let first = at as f64 * TILE as f64 - 0.5;
            let place = |i: usize| ((first + i as f64) * step).clamp(0.0, n - 1e-6);
            (0..TILE_PX).map(place).collect()
        };
        let (xs, ys) = (places(self.key.col), places(self.key.row));
        let texels = if step > self.rock.cell_size() as f64 {
            self.mean_colors(step, &xs, &ys)
        } else {
            self.smooth_edges(&xs, &ys)
        };
        bytemuck::cast_slice(&texels).to_vec()
    }

    /// The mean color of the cells around each place.
    fn mean_colors(&self, step: f64, xs: &[f64], ys: &[f64]) -> Vec<[u8; 4]> {
        let side = ((TILE_SIZE as f64 / step).ceil() as usize).next_power_of_two();
        let block = |place: &f64| {
            let block = (place * side as f64 / TILE_SIZE as f64) as usize;
            (block / side, block % side)
        };
        let xs: Vec<_> = xs.iter().map(block).collect();
        let mut tiles: HashMap<(usize, usize), Colors> = HashMap::new();
        let mut out = Vec::with_capacity(xs.len() * ys.len());
        for (row, y) in ys.iter().map(block) {
            for &(column, x) in &xs {
                let face = usize::from(self.key.face);
                let colors = (tiles.entry((column, row)))
                    .or_insert_with(|| self.reduced((face, column, row), side));
                out.push((colors.as_ref()).map_or([0; 4], |colors| colors[y * side + x]));
            }
        }
        out
    }

    /// The mean colors of `side` by `side` blocks of a tile of the heightmap.
    fn reduced(&self, tile: MapTile, side: usize) -> Colors {
        if side > KEPT_SIDE {
            return self.blocks(tile, side);
        }
        let kept = || self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let found = kept().get(&tile).cloned();
        let cells = TILE_SIZE / self.rock.cell_size();
        let from = KEPT_SIDE.min(cells);
        let colors = found.unwrap_or_else(|| {
            let colors = self.blocks(tile, from);
            kept().insert(tile, colors.clone());
            colors
        })?;
        Some(Arc::new(means(from, side, |at| colors[at])))
    }

    /// `reduced` from the cells of the tile.
    fn blocks(&self, tile: MapTile, side: usize) -> Colors {
        let types = self.rock.top_types(tile)?;
        let cells = TILE_SIZE / self.rock.cell_size();
        let color = |at: usize| self.colors[usize::from(types[at])];
        Some(Arc::new(means(cells, side, color)))
    }

    /// The color of the type with the most weight at each place. The weights
    /// are those of a linear blend of the 4 cells around the place.
    fn smooth_edges(&self, xs: &[f64], ys: &[f64]) -> Vec<[u8; 4]> {
        let cell = self.rock.cell_size();
        let last = self.rock.face_size().div_ceil(cell) - 1;
        let near = |place: &f64| {
            let at = place / cell as f64 - 0.5;
            let low = at.floor();
            let index = |at: f64| (at.max(0.0) as usize).min(last);
            ([index(low), index(low + 1.0)], at - low)
        };
        let xs: Vec<_> = xs.iter().map(near).collect();
        let side = TILE_SIZE / cell;
        let face = usize::from(self.key.face);
        let mut tiles: HashMap<(usize, usize), Option<Vec<u8>>> = HashMap::new();
        let mut out = Vec::with_capacity(xs.len() * ys.len());
        for (rows, v) in ys.iter().map(near) {
            // The types of the cells of the two rows, from the first column.
            let first = xs[0].0[0];
            let count = xs[xs.len() - 1].0[1] - first + 1;
            let types = rows.map(|y| {
                let mut line = Vec::with_capacity(count);
                for x in first..first + count {
                    let tile = (tiles.entry((x / side, y / side)))
                        .or_insert_with(|| self.rock.top_types((face, x / side, y / side)));
                    let at = y % side * side + x % side;
                    line.push(tile.as_ref().map_or(0, |types| types[at]));
                }
                line
            });
            for &(columns, u) in &xs {
                let kinds = [0, 1, 2, 3].map(|k| types[k / 2][columns[k % 2] - first]);
                let weights = [(1.0 - u) * (1.0 - v), u * (1.0 - v), (1.0 - u) * v, u * v];
                let weight = |kind: u8| -> f64 {
                    let same = (0..4).filter(|&k| kinds[k] == kind);
                    same.map(|k| weights[k]).sum()
                };
                let most = if kinds.iter().all(|&kind| kind == kinds[0]) {
                    kinds[0]
                } else {
                    let heavier = |a: &u8, b: &u8| weight(*a).total_cmp(&weight(*b));
                    kinds.into_iter().max_by(heavier).unwrap_or(0)
                };
                out.push(self.colors[usize::from(most)]);
            }
        }
        out
    }
}

/// The mean colors of `to` by `to` blocks of a square of `from` by `from`
/// colors.
fn means(from: usize, to: usize, color: impl Fn(usize) -> [u8; 4]) -> Vec<[u8; 4]> {
    let wide = from / to;
    let mut sums = vec![[0u32; 4]; to * to];
    for y in 0..from {
        for x in 0..from {
            let sum = &mut sums[y / wide * to + x / wide];
            for (sum, c) in sum.iter_mut().zip(color(y * from + x)) {
                *sum += u32::from(c);
            }
        }
    }
    let count = (wide * wide) as u32;
    (sums.into_iter())
        .map(|sum| sum.map(|c| ((c + count / 2) / count) as u8))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vale_terrain::{Elevation, Heightmap, RockRule, TexelRect};

    const N: usize = 1024;

    /// Land on face 0 with layers that a cut at an angle uncovers.
    fn land(cell: usize) -> Heightmap {
        let elevation = Elevation::default();
        let mut map = Heightmap::new(N, elevation.level(-50.0));
        map.set_rock_detail(Some(cell));
        let rect = TexelRect {
            x0: 100,
            y0: 100,
            x1: 700,
            y1: 500,
        };
        let mut fill = |rule, meters: &dyn Fn(usize) -> f64| {
            let level = |i: usize| elevation.level(meters(i % 600));
            let levels: Vec<u16> = (0..600 * 400).map(level).collect();
            map.begin_stroke_with(rule, 3);
            map.store_rect(0, rect, &levels);
            assert!(map.end_stroke());
        };
        fill(RockRule::New, &|_| 4000.0);
        fill(RockRule::Surface, &|x| 4000.0 - 6.0 * x as f64);
        map
    }

    fn work(map: &Heightmap, key: TileKey) -> RockWork {
        let mut tiles = RockTiles::new(map.rock().unwrap().clone());
        tiles.wanted = vec![key];
        tiles.missing().pop().unwrap()
    }

    fn texel(picture: &[u8], x: usize, y: usize) -> &[u8] {
        &picture[((y + 1) * TILE_PX + x + 1) * 4..][..4]
    }

    fn key(level: u8, col: u32, row: u32) -> TileKey {
        TileKey {
            face: 0,
            level,
            col,
            row,
        }
    }

    #[test]
    fn a_tile_has_the_color_of_the_top_layer_of_each_cell() {
        for (cell, level) in [(1, 2), (2, 1), (4, 0)] {
            let map = land(cell);
            let work = work(&map, key(level, 0, 0));
            let picture = work.render();
            assert_eq!(picture.len(), TILE_PX * TILE_PX * 4);
            let mut seen = std::collections::BTreeSet::new();
            let want = colors(map.rock().unwrap());
            for (x, y) in (0..TILE * TILE).step_by(211).map(|i| (i % TILE, i / TILE)) {
                let dir = map.texel_dir(0, x * cell, y * cell);
                let top = map
                    .rock()
                    .unwrap()
                    .pieces_at(dir)
                    .first()
                    .map_or(0, |p| p.0);
                let want = want[usize::from(top)];
                assert_eq!(texel(&picture, x, y), want, "{cell}: {x}, {y}");
                seen.insert(top);
            }
            assert!(seen.len() > 2 && seen.contains(&0), "{seen:?}");
        }
    }

    #[test]
    fn a_coarse_tile_has_the_mean_color() {
        let map = land(2);
        let (coarse, fine) = (key(0, 0, 0), key(1, 0, 0));
        let (coarse, fine) = (work(&map, coarse).render(), work(&map, fine).render());
        for (x, y) in (0..TILE / 2).flat_map(|y| (0..TILE / 2).map(move |x| (x, y))) {
            for k in 0..4 {
                let part = |i: usize| i32::from(texel(&fine, 2 * x + i % 2, 2 * y + i / 2)[k]);
                let mean = (0..4).map(part).sum::<i32>() / 4;
                assert!((i32::from(texel(&coarse, x, y)[k]) - mean).abs() <= 1);
            }
        }
    }

    #[test]
    fn a_change_renders_only_the_tiles_over_it() {
        let mut map = land(2);
        let mut tiles = RockTiles::new(map.rock().unwrap().clone());
        assert_eq!(tiles.max_level(), 3);
        tiles.wanted = (0..8)
            .flat_map(|row| (0..8).map(move |col| key(3, col, row)))
            .chain([key(0, 0, 0)])
            .collect();
        let show = |tiles: &mut RockTiles| {
            let work = tiles.missing();
            for work in &work {
                tiles.pending.remove(&work.key);
                let generation = work.change;
                let slot = 0;
                tiles.tiles.insert(work.key, Resident { slot, generation });
            }
            work.len()
        };
        assert_eq!(show(&mut tiles), 65);
        tiles.follow(map.rock().unwrap().clone());
        assert_eq!(show(&mut tiles), 0);
        // One tile of the heightmap is under 4 tiles of this level. The tiles
        // next to them read its cells at their edges.
        map.begin_stroke_with(RockRule::Surface, 1);
        map.set(0, 300, 300, 0);
        map.end_stroke();
        tiles.follow(map.rock().unwrap().clone());
        assert_eq!(show(&mut tiles), 17);
        assert!(map.undo());
        tiles.follow(map.rock().unwrap().clone());
        assert_eq!(show(&mut tiles), 17);
    }

    #[test]
    fn softer_rock_is_lighter() {
        let light = |hardness: f64| {
            let [r, g, b, _] = color(hardness).map(f64::from);
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let steps: Vec<f64> = [0.0, 0.1, 0.2, 0.75, 0.88, 1.0].map(light).to_vec();
        assert!(steps.windows(2).all(|pair| pair[0] > pair[1]), "{steps:?}");
    }
}
