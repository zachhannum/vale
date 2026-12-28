//! The detail of the raster layers in the map frames and in the view.
//!
//! A frame and the view of the globe or the flat map draw a raster layer
//! from its copy on the GPU. Where one of them needs more texels than the
//! copy has, the layer gets a detail map: a finer reduced copy of the whole
//! heightmap, with tiles only where the frames and the view show it. The
//! detail map holds the levels from level 0 up to the coarser of the two
//! levels of the smooth field, the land and the sea floor, so a frame that
//! reads it smooths from these levels alone.
//!
//! A frame or the view uses its detail map when each tile under it is
//! there. Until then it uses the copy, or a detail map of another level
//! that has the tiles under it.

use std::collections::HashMap;
use std::f64::consts::FRAC_PI_2;
use std::ops::Range;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use vale_sphere::{Point, Projection, ProjectionSpec};
use vale_store::RasterId;
use vale_terrain::{
    FACES, Heightmap, TILE_SIZE, TexelRect, block_mean, face_dir, face_of, level_size, max_level,
    unwarp, warp,
};

use crate::frame::{FrameDraw, FramePlace};
use crate::gpu::{LayerKey, Link, MapKey, MapKind, Op};
use crate::math::{V3, add, angle, lonlat_to_dir, normalize, scale};

/// The memory of the GPU for the detail maps, in bytes.
pub const DETAIL_BUDGET: u64 = 256 << 20;

/// The most tiles that wait for the project file at one time.
pub const DETAIL_IN_FLIGHT: usize = 32;

/// A detail map that no frame used for this number of frames goes away.
pub const IDLE_FRAMES: u64 = 60;

/// The number of the view of the globe or the flat map among the frames.
pub const VIEW: u32 = u32::MAX;

/// Pixels between two points of the grid of a frame.
const GRID_PIXELS: u32 = 32;

/// The most points along one side of the grid of a frame.
const GRID_MAX: usize = 48;

/// The most points along one side of a cell of the grid that the window
/// of a frame reads.
const CELL_MAX: usize = 8;

/// A tile of a level: its face, its column, and its row.
pub type TileKey = (usize, usize, usize);

/// The number of texels along one side of a tile of a detail map with a
/// face of `face_size` texels.
pub fn tile_size(face_size: u32) -> usize {
    TILE_SIZE.max(face_size as usize / 32)
}

/// A new number for the texels of a raster layer. Each change of the
/// texels gets a new number, so a detail map of other texels is stale.
pub fn next_edits() -> u64 {
    static EDITS: AtomicU64 = AtomicU64::new(1);
    EDITS.fetch_add(1, Ordering::Relaxed)
}

/// One tile of a detail map that the globe asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DetailRequest {
    pub raster: RasterId,
    /// The generation of the detail map on the GPU.
    pub generation: u64,
    /// The level of the whole heightmap. A texel of the detail map is the
    /// mean of `1 << level` by `1 << level` texels of the whole heightmap.
    pub level: u32,
    /// The number of levels of the detail map in the tiles.
    pub levels: u32,
    /// Texels along one side of a face of the detail map.
    pub face_size: u32,
    /// Texels along one side of a face of the whole heightmap.
    pub full_face_size: u32,
    pub face: usize,
    /// The column and the row of the tile in the detail map.
    pub column: usize,
    pub row: usize,
    /// The texels of the tile, in the texels of the detail map.
    pub rect: TexelRect,
    /// The texels of the whole heightmap under the tile.
    pub source: TexelRect,
}

impl DetailRequest {
    /// The columns and the rows of the tiles of the whole heightmap under
    /// the tile, for tiles of `tile` texels.
    pub fn source_tiles(&self, tile: usize) -> (Range<usize>, Range<usize>) {
        let s = self.source;
        (
            s.x0 / tile..s.x1.div_ceil(tile),
            s.y0 / tile..s.y1.div_ceil(tile),
        )
    }

    fn key(&self) -> TileKey {
        (self.face, self.column, self.row)
    }
}

/// The texels of one tile of a detail map: level 0, and the block of each
/// higher level under it, one entry for each of `req.levels` levels. `map`
/// is the whole heightmap. It needs only the tiles under `req.source`.
pub fn detail_tile(map: &Heightmap, req: &DetailRequest) -> Vec<Vec<u16>> {
    let mut level0 = Vec::new();
    map.read_reduced(req.face, req.rect, 1 << req.level, &mut level0);
    let mut out = vec![level0];
    for (k, rect) in (0..).zip(level_rects(req)).take(req.levels as usize - 1) {
        let (_, block) = next_block(&out[k as usize], rect, level_size(req.face_size, k));
        out.push(block);
    }
    out
}

/// The rectangle of each level of the tile of a request, from level 0.
fn level_rects(req: &DetailRequest) -> impl Iterator<Item = TexelRect> {
    let face_size = req.face_size;
    let mut rect = req.rect;
    (0..req.levels).map(move |k| {
        let at = rect;
        rect = next_rect(rect, level_size(face_size, k));
        at
    })
}

/// The number of levels of a detail map with a face of `face_size` texels
/// at `level` of the whole heightmap, for a smooth field whose coarser
/// level is `coarse`. It has level 1 or more. The band edges of level `k`
/// read texels of level 0 up to `5 << k` texels from a pixel, and the
/// margin of the window is one tile, so `5 << k` stays within one tile.
pub fn detail_levels(face_size: u32, level: u32, coarse: f64) -> u32 {
    let tile = tile_size(face_size);
    let most = (tile / 5).ilog2().min(max_level(face_size)).max(1);
    let k = (coarse - f64::from(level)).ceil();
    let k = if k.is_nan() {
        1
    } else {
        k.clamp(1.0, f64::from(most)) as u32
    };
    k + 1
}

/// The rectangle of the next level under a rectangle of a level, on a face
/// of `face_size` texels at that level. `rect` starts at even texels.
fn next_rect(rect: TexelRect, face_size: u32) -> TexelRect {
    let half = level_size(face_size, 1) as usize;
    TexelRect {
        x0: rect.x0 / 2,
        y0: rect.y0 / 2,
        x1: rect.x1.div_ceil(2).min(half),
        y1: rect.y1.div_ceil(2).min(half),
    }
}

/// The texels of the next level under the texels of a rectangle of a
/// level. Each is the mean of 2 by 2 texels, as in `smooth::next_level`.
fn next_block(data: &[u16], rect: TexelRect, face_size: u32) -> (TexelRect, Vec<u16>) {
    let next = next_rect(rect, face_size);
    let width = rect.x1 - rect.x0;
    let mut out = Vec::with_capacity((next.x1 - next.x0) * (next.y1 - next.y0));
    for y in next.y0..next.y1 {
        for x in next.x0..next.x1 {
            let mut sum = 0u32;
            for (bx, by) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (sx, sy) = (2 * x + bx - rect.x0, 2 * y + by - rect.y0);
                sum += u32::from(data[sy * width + sx]);
            }
            out.push(block_mean(sum, 4, x, y));
        }
    }
    (next, out)
}

/// The memory of a pool of tiles on the GPU with `tiles` tiles at its
/// peak, in bytes. The pool grows by chunks that double it.
fn pool_bytes(tiles: usize, tile: usize) -> u64 {
    const LAYER_TILES: usize = 8;
    let layers = tiles.div_ceil(LAYER_TILES * LAYER_TILES);
    let layers = if layers == 0 {
        0
    } else {
        layers.next_power_of_two()
    };
    let side = (LAYER_TILES * tile) as u64;
    layers as u64 * side * side * 2
}

/// The memory of the table of a detail map of `levels` levels, in bytes.
/// Each level has a table of the size of level 0.
fn table_bytes(face_size: u32, tile: usize, levels: u32) -> u64 {
    let per_side = (face_size as usize).div_ceil(tile) as u64;
    per_side * per_side * FACES as u64 * u64::from(levels) * 4
}

/// The memory of a detail map of `levels` levels with `tiles` tiles of
/// level 0, in bytes.
fn map_bytes(face_size: u32, levels: u32, tiles: &[TileKey]) -> u64 {
    let tile = tile_size(face_size);
    let mut count = tiles.len();
    for k in 1..levels {
        let mut parents: Vec<TileKey> = tiles.iter().map(|&t| parent(t, k)).collect();
        parents.sort_unstable();
        parents.dedup();
        count += parents.len();
    }
    table_bytes(face_size, tile, levels) + pool_bytes(count, tile)
}

/// The tile of level `k` over a tile of level 0. Each level has tiles of
/// the same number of texels.
fn parent((face, column, row): TileKey, k: u32) -> TileKey {
    (face, column >> k, row >> k)
}

/// The places that a frame shows: a grid of pixels of its target, with the
/// direction under each.
#[derive(Debug)]
pub struct Grid {
    cols: usize,
    rows: usize,
    /// Pixels between two points along x and along y.
    step: [f64; 2],
    dirs: Vec<Option<V3>>,
    /// The results of `tiles`, by face size and margin.
    tiles: Mutex<HashMap<(u32, bool), Vec<TileKey>>>,
}

impl Grid {
    /// The grid of a frame, with `projection` of radius 1.
    pub fn new(place: &FramePlace, size: [u32; 2], projection: &Projection) -> Grid {
        let (sin, cos) = place.rotation.sin_cos();
        let units = f64::from(place.units_to_pixels);
        Grid::from_fn(size, |x, y| {
            let tx = (x - f64::from(place.center[0])) / units;
            let ty = (y - f64::from(place.center[1])) / units;
            let point = Point::new(
                tx * cos + ty * sin + f64::from(place.map_center[0]),
                tx * sin - ty * cos + f64::from(place.map_center[1]),
            );
            let dir = projection.inverse(point);
            dir.map(|[lon, lat]| lonlat_to_dir(lon, lat))
        })
    }

    /// The grid of a target of `size` pixels. `dir_at` gives the direction
    /// under a pixel, or `None` off the world.
    pub fn from_fn(size: [u32; 2], dir_at: impl Fn(f64, f64) -> Option<V3>) -> Grid {
        let count = |pixels: u32| ((pixels / GRID_PIXELS) as usize + 2).min(GRID_MAX);
        let (cols, rows) = (count(size[0]), count(size[1]));
        let step = [
            f64::from(size[0]) / (cols - 1) as f64,
            f64::from(size[1]) / (rows - 1) as f64,
        ];
        let mut dirs = Vec::with_capacity(cols * rows);
        for row in 0..rows {
            for col in 0..cols {
                dirs.push(dir_at(col as f64 * step[0], row as f64 * step[1]));
            }
        }
        Grid {
            cols,
            rows,
            step,
            dirs,
            tiles: Mutex::default(),
        }
    }

    fn at(&self, col: usize, row: usize) -> Option<V3> {
        self.dirs[row * self.cols + col]
    }

    /// The fewest radians of the world in one pixel. A pixel spans more
    /// radians along one axis than along the other on most projections,
    /// and the larger of the two counts. `None`: the frame shows no world.
    fn radians_per_pixel(&self) -> Option<f64> {
        let mut least: Option<f64> = None;
        for row in 0..self.rows - 1 {
            for col in 0..self.cols - 1 {
                let (Some(a), Some(b), Some(c)) = (
                    self.at(col, row),
                    self.at(col + 1, row),
                    self.at(col, row + 1),
                ) else {
                    continue;
                };
                let along = (angle(a, b) / self.step[0]).max(angle(a, c) / self.step[1]);
                least = Some(least.map_or(along, |l| l.min(along)));
            }
        }
        least.filter(|l| *l > 0.0)
    }

    /// Calls `each` with directions under the grid and the radians of one
    /// pixel there, along the axis with fewer radians: the points of each
    /// cell, and points between them closer
    /// than half of `span` for that pixel. A cell at the edge of the world
    /// gives its points with the pixel of their side that shows.
    pub fn sample(&self, mut each: impl FnMut(V3, f64), span: impl Fn(f64) -> f64) {
        for row in 0..self.rows - 1 {
            for col in 0..self.cols - 1 {
                let corners = [
                    self.at(col, row),
                    self.at(col + 1, row),
                    self.at(col, row + 1),
                    self.at(col + 1, row + 1),
                ];
                let along = |p: Option<V3>, q: Option<V3>, step: f64| Some(angle(p?, q?) / step);
                let px = [
                    along(corners[0], corners[1], self.step[0]),
                    along(corners[2], corners[3], self.step[0]),
                    along(corners[0], corners[2], self.step[1]),
                    along(corners[1], corners[3], self.step[1]),
                ];
                let Some(px) = px.into_iter().flatten().reduce(f64::min) else {
                    continue;
                };
                let [Some(a), Some(b), Some(c), Some(d)] = corners else {
                    corners.into_iter().flatten().for_each(|p| each(p, px));
                    continue;
                };
                let widest = angle(a, d).max(angle(b, c));
                let n = ((2.0 * widest / span(px)).ceil() as usize).clamp(1, CELL_MAX);
                for i in 0..=n {
                    for j in 0..=n {
                        let (u, v) = (i as f64 / n as f64, j as f64 / n as f64);
                        let top = add(scale(a, 1.0 - u), scale(b, u));
                        let bottom = add(scale(c, 1.0 - u), scale(d, u));
                        each(normalize(add(scale(top, 1.0 - v), scale(bottom, v))), px);
                    }
                }
            }
        }
    }

    /// The direction under the middle of the grid, if it shows the world.
    pub fn middle(&self) -> Option<V3> {
        self.at(self.cols / 2, self.rows / 2)
    }

    /// The tiles of a detail map with a face of `face_size` texels under the
    /// grid, sorted. With `margin`, one tile more on each side.
    fn tiles(&self, face_size: u32, margin: bool) -> Vec<TileKey> {
        let mut tiles = self.tiles.lock().unwrap_or_else(PoisonError::into_inner);
        let found = tiles.entry((face_size, margin));
        found
            .or_insert_with(|| self.find_tiles(face_size, margin))
            .clone()
    }

    fn find_tiles(&self, face_size: u32, margin: bool) -> Vec<TileKey> {
        let tile = tile_size(face_size);
        // The angle of one tile.
        let span = FRAC_PI_2 * tile as f64 / f64::from(face_size);
        let mut out: Vec<TileKey> = Vec::new();
        let mut add_point = |d: V3| {
            let key = tile_of(d, face_size, tile);
            if out.last() != Some(&key) {
                out.push(key);
            }
        };
        for row in 0..self.rows - 1 {
            for col in 0..self.cols - 1 {
                let corners = [
                    self.at(col, row),
                    self.at(col + 1, row),
                    self.at(col, row + 1),
                    self.at(col + 1, row + 1),
                ];
                let [Some(a), Some(b), Some(c), Some(d)] = corners else {
                    corners.into_iter().flatten().for_each(&mut add_point);
                    continue;
                };
                let widest = angle(a, b)
                    .max(angle(a, c))
                    .max(angle(b, d))
                    .max(angle(c, d));
                let n = ((2.0 * widest / span).ceil() as usize).clamp(1, CELL_MAX);
                for i in 0..=n {
                    for j in 0..=n {
                        let (u, v) = (i as f64 / n as f64, j as f64 / n as f64);
                        let top = add(scale(a, 1.0 - u), scale(b, u));
                        let bottom = add(scale(c, 1.0 - u), scale(d, u));
                        add_point(normalize(add(scale(top, 1.0 - v), scale(bottom, v))));
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        if margin {
            let mut ring: Vec<TileKey> = (out.iter())
                .flat_map(|&key| around(key, face_size, tile))
                .collect();
            ring.sort_unstable();
            ring.dedup();
            out = ring;
        }
        out
    }
}

/// A tile and the 8 tiles around it, across the edges of its face.
fn around((face, col, row): TileKey, face_size: u32, tile: usize) -> impl Iterator<Item = TileKey> {
    let side = tile as f64 / f64::from(face_size);
    // The equal-angle coordinate of the middle of the tile `k` tiles from
    // the tile `c`. A tile beyond the edge of the face is on the next face.
    let at = move |c: usize, k: i32| {
        let s = 2.0 * (c as f64 + 0.5 + f64::from(k)) * side - 1.0;
        unwarp(s.clamp(-1.5, 1.5))
    };
    (-1..=1).flat_map(move |i| {
        (-1..=1).map(move |j| tile_of(face_dir(face, at(col, i), at(row, j)), face_size, tile))
    })
}

/// The tile of a detail map under a direction.
pub fn tile_of(d: V3, face_size: u32, tile: usize) -> TileKey {
    let (face, a, b) = face_of(d);
    let n = face_size as usize;
    let texel = |s: f64| (((warp(s) + 1.0) / 2.0 * n as f64) as usize).min(n - 1);
    (face, texel(a) / tile, texel(b) / tile)
}

/// One raster layer in one frame or in the view, for `Details::want_frames`
/// and `Details::want_view`.
#[derive(Clone, Copy, Debug)]
pub struct Shown {
    /// The number of the frame, or `VIEW`.
    pub frame: u32,
    pub raster: RasterId,
    /// Texels along one side of a face of the whole heightmap.
    pub full_face: u32,
    /// Texels along one side of a face of the copy that the frame reads
    /// without a detail map.
    pub copy_face: u32,
    /// The level of the texels that no tile holds.
    pub base: u16,
    /// The number of the texels of the layer, from `next_edits`.
    pub edits: u64,
    /// The finer level of the smooth field of the frame, for the whole
    /// heightmap.
    pub lod: f64,
    /// The coarser level of the smooth field of the frame, for the whole
    /// heightmap.
    pub coarse: f64,
}

/// The level of the whole heightmap that a frame reads a layer at, from 0
/// to `coarsest`. `lod` is the level of the smooth field, and
/// `radians_per_pixel` is the fewest radians of the world in one pixel.
/// The level has one texel or more in each pixel.
pub fn frame_level(full_face: u32, coarsest: u32, lod: f64, radians_per_pixel: f64) -> u32 {
    let texels = radians_per_pixel * f64::from(full_face) / FRAC_PI_2;
    let level = lod.max(texels.log2()).floor();
    if level.is_nan() || level < 0.0 {
        return 0;
    }
    (level as u32).min(coarsest)
}

/// The tiles of the detail map that one frame or the view needs for one
/// raster layer.
#[derive(Clone, Debug)]
struct Need {
    frame: u32,
    raster: RasterId,
    full_face: u32,
    /// The level of the copy. A need at this level is no need.
    coarsest: u32,
    level: u32,
    /// The coarser level of the smooth field, for the whole heightmap.
    coarse: f64,
    base: u16,
    edits: u64,
    tiles: Vec<TileKey>,
    /// A detail map of another level that has each tile of the window, for
    /// the time until the map of `level` has them.
    fallback: Option<MapKey>,
}

impl Need {
    fn face_size(&self) -> u32 {
        self.full_face.div_ceil(1 << self.level)
    }

    /// The number of levels of the detail map that the need reads.
    fn levels(&self) -> u32 {
        detail_levels(self.face_size(), self.level, self.coarse)
    }
}

/// One detail map on the GPU.
#[derive(Debug)]
struct DetailMap {
    key: MapKey,
    raster: RasterId,
    edits: u64,
    full_face: u32,
    level: u32,
    levels: u32,
    /// Each tile of level 0 that the GPU has, with the tick of its last
    /// use.
    tiles: HashMap<TileKey, u64>,
    /// For each level from level 1, each tile that the GPU has, with the
    /// number of its tiles of level 0 that the GPU has.
    parents: Vec<HashMap<TileKey, usize>>,
    /// The most tiles of all levels that the GPU had at one time.
    peak: usize,
    /// The tick of the last use.
    used: u64,
}

impl DetailMap {
    fn bytes(&self) -> u64 {
        let tile = tile_size(self.key.face_size);
        table_bytes(self.key.face_size, tile, self.levels) + pool_bytes(self.peak, tile)
    }

    fn held(&self) -> usize {
        self.tiles.len() + self.parents.iter().map(HashMap::len).sum::<usize>()
    }

    /// True if the map has `levels` levels or more, for a need of the same
    /// layer, level, and texels.
    fn serves(&self, need: &Need) -> bool {
        self.raster == need.raster
            && self.level == need.level
            && self.edits == need.edits
            && self.levels >= need.levels()
    }

    fn has_all(&self, tiles: &[TileKey]) -> bool {
        tiles.iter().all(|t| self.tiles.contains_key(t))
    }

    fn request(&self, (face, column, row): TileKey) -> DetailRequest {
        let size = self.key.face_size as usize;
        let tile = tile_size(self.key.face_size);
        let rect = TexelRect {
            x0: column * tile,
            y0: row * tile,
            x1: ((column + 1) * tile).min(size),
            y1: ((row + 1) * tile).min(size),
        };
        let factor = 1 << self.level;
        let full = self.full_face as usize;
        let source = TexelRect {
            x0: rect.x0 * factor,
            y0: rect.y0 * factor,
            x1: (rect.x1 * factor).min(full),
            y1: (rect.y1 * factor).min(full),
        };
        DetailRequest {
            raster: self.raster,
            generation: self.key.generation,
            level: self.level,
            levels: self.levels,
            face_size: self.key.face_size,
            full_face_size: self.full_face,
            face,
            column,
            row,
            rect,
            source,
        }
    }

    /// Takes one tile of level 0 from the GPU, and each tile of a higher
    /// level over it when no other tile under that tile is there.
    fn release(&mut self, key: TileKey, link: Option<&Link>) {
        if self.tiles.remove(&key).is_none() {
            return;
        }
        let release = |level: u32, (face, column, row): TileKey| {
            if let Some(link) = link {
                let face = face as u32;
                link.push(
                    self.key,
                    Op::ReleaseTile {
                        level,
                        face,
                        column,
                        row,
                    },
                );
            }
        };
        release(0, key);
        for (k, parents) in (1..).zip(&mut self.parents) {
            let up = parent(key, k);
            let count = parents.entry(up).or_insert(1);
            *count -= 1;
            if *count == 0 {
                parents.remove(&up);
                release(k, up);
            }
        }
    }
}

/// The key of the grid of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GridKey {
    place: FramePlace,
    size: [u32; 2],
    spec: ProjectionSpec,
}

/// The detail maps of the raster layers, and what the frames and the view
/// need.
#[derive(Default)]
pub struct Details {
    maps: Vec<DetailMap>,
    needs: Vec<Need>,
    /// The frames of the last `want_frames`.
    frames: Vec<u32>,
    /// The raster layers of the last `want_frames`.
    frame_shown: Vec<Shown>,
    /// The grid of the view and its raster layers, from the last
    /// `want_view`.
    view: Option<(Arc<Grid>, Vec<Shown>)>,
    /// The frames, and `VIEW`, that read a raster layer at a coarser level
    /// than their pixels need, because of the budget.
    coarser: Vec<u32>,
    /// The grid of each frame of the last `want_frames`.
    grids: Vec<(u32, GridKey, Arc<Grid>)>,
    projections: Vec<(ProjectionSpec, Rc<Projection>)>,
    /// The tiles that wait for the project file.
    in_flight: Vec<DetailRequest>,
    /// The count of the calls of `want_frames` and `want_view`.
    tick: u64,
    /// The count of the frames since the last `want_frames`.
    idle: u64,
    /// The count of the frames since the last `want_view`.
    view_idle: u64,
    /// The memory of the GPU for the detail maps, in bytes. `None`:
    /// `DETAIL_BUDGET`.
    pub budget: Option<u64>,
}

impl Details {
    fn budget(&self) -> u64 {
        self.budget.unwrap_or(DETAIL_BUDGET)
    }

    fn projection(&mut self, spec: ProjectionSpec) -> Option<Rc<Projection>> {
        if let Some((_, p)) = self.projections.iter().find(|(s, _)| *s == spec) {
            return Some(p.clone());
        }
        let projection = Rc::new(Projection::new(spec, 1.0).ok()?);
        self.projections.push((spec, projection.clone()));
        Some(projection)
    }

    /// The grid of a frame, from the last `want_frames` if the frame did not
    /// move.
    fn grid(&mut self, frame: &FrameDraw) -> Option<Arc<Grid>> {
        let key = GridKey {
            place: frame.place,
            size: [frame.rect[2], frame.rect[3]],
            spec: frame.mesh.spec,
        };
        let old = self
            .grids
            .iter()
            .find(|(id, k, _)| *id == frame.id && *k == key);
        if let Some((_, _, grid)) = old {
            return Some(grid.clone());
        }
        let projection = self.projection(key.spec)?;
        Some(Arc::new(Grid::new(&frame.place, key.size, &projection)))
    }

    /// Finds the tiles that each frame needs for each raster layer in
    /// `shown`, and makes the detail maps for them. The needs of the view
    /// stay. A tile that no frame needs any more stays until the maps go
    /// over the budget. A tile that waits for the project file and that no
    /// frame needs is cancelled. `link`: the GPU gets the changes.
    /// `generations` counts the maps on the GPU.
    pub fn want_frames(
        &mut self,
        frames: &[FrameDraw],
        shown: &[Shown],
        link: Option<&Link>,
        generations: &mut u64,
    ) {
        self.idle = 0;
        let mut grids = Vec::new();
        for frame in frames {
            if let Some(grid) = self.grid(frame) {
                let key = GridKey {
                    place: frame.place,
                    size: [frame.rect[2], frame.rect[3]],
                    spec: frame.mesh.spec,
                };
                grids.push((frame.id, key, grid));
            }
        }
        self.grids = grids;
        self.frames = frames.iter().map(|frame| frame.id).collect();
        self.frame_shown = shown.to_vec();
        self.take_edits(shown);
        self.plan(link, generations);
    }

    /// Finds the tiles that the view needs for each raster layer in
    /// `shown`, as `want_frames` does for the frames. `grid` is the grid of
    /// the view. The needs of the frames stay.
    pub fn want_view(
        &mut self,
        grid: Arc<Grid>,
        shown: &[Shown],
        link: Option<&Link>,
        generations: &mut u64,
    ) {
        self.view_idle = 0;
        self.view = Some((grid, shown.to_vec()));
        self.take_edits(shown);
        self.plan(link, generations);
    }

    /// Gives the texels of `shown` to the raster layers of the frames and
    /// of the view, so the older input does not hold old texels.
    fn take_edits(&mut self, shown: &[Shown]) {
        let view = self.view.iter_mut().flat_map(|(_, s)| s.iter_mut());
        for s in self.frame_shown.iter_mut().chain(view) {
            if let Some(new) = shown.iter().find(|n| n.raster == s.raster) {
                s.edits = new.edits;
                s.base = new.base;
            }
        }
    }

    /// Finds the needs of the frames and of the view, and makes the detail
    /// maps for them.
    fn plan(&mut self, link: Option<&Link>, generations: &mut u64) {
        self.tick += 1;
        let view = self.view.iter().flat_map(|(_, s)| s.iter());
        let shown: Vec<Shown> = self.frame_shown.iter().chain(view).copied().collect();

        // The maps of texels that changed go away.
        let stale = |map: &DetailMap| {
            shown
                .iter()
                .any(|s| s.raster == map.raster && s.edits != map.edits)
        };
        self.maps.retain(|map| !stale(map));

        let mut needs = Vec::new();
        for s in &shown {
            let Some(grid) = self.grid_of(s.frame) else {
                continue;
            };
            let Some(radians) = grid.radians_per_pixel() else {
                continue;
            };
            let coarsest = (s.full_face / s.copy_face.max(1)).max(1).ilog2();
            let level = frame_level(s.full_face, coarsest, s.lod, radians);
            if level >= coarsest {
                continue;
            }
            let face = s.full_face.div_ceil(1 << level);
            needs.push(Need {
                frame: s.frame,
                raster: s.raster,
                full_face: s.full_face,
                coarsest,
                level,
                coarse: s.coarse,
                base: s.base,
                edits: s.edits,
                tiles: grid.tiles(face, true),
                fallback: None,
            });
        }
        let wanted: Vec<(u32, RasterId, u32)> =
            needs.iter().map(|n| (n.frame, n.raster, n.level)).collect();
        self.fit_budget(&mut needs);
        self.coarser = wanted
            .into_iter()
            .filter(|&(frame, raster, level)| {
                let kept = needs
                    .iter()
                    .find(|n| n.frame == frame && n.raster == raster);
                kept.is_none_or(|n| n.level != level)
            })
            .map(|(frame, ..)| frame)
            .collect();

        // A map for each need.
        for need in &needs {
            let found = self.maps.iter_mut().find(|m| m.serves(need));
            let map = match found {
                Some(map) => map,
                None => {
                    *generations += 1;
                    let levels = need.levels();
                    let key = MapKey {
                        layer: LayerKey::Raster(need.raster),
                        generation: *generations,
                        kind: MapKind::Detail {
                            level: need.level,
                            levels,
                        },
                        face_size: need.face_size(),
                    };
                    if let Some(link) = link {
                        link.push(key, Op::Reset(need.base));
                    }
                    self.maps.push(DetailMap {
                        key,
                        raster: need.raster,
                        edits: need.edits,
                        full_face: need.full_face,
                        level: need.level,
                        levels,
                        tiles: HashMap::new(),
                        parents: vec![HashMap::new(); levels as usize - 1],
                        peak: 0,
                        used: self.tick,
                    });
                    self.maps.last_mut().expect("pushed above")
                }
            };
            map.used = self.tick;
            for tile in &need.tiles {
                if let Some(used) = map.tiles.get_mut(tile) {
                    *used = self.tick;
                }
            }
        }

        // A frame whose map is not ready keeps the map that it used, if
        // that map has each tile of the window. The tiles of the margin can
        // be missing, so a small move keeps the map.
        let old_needs = std::mem::take(&mut self.needs);
        for need in &mut needs {
            if self.map_of(need).is_some_and(|m| m.has_all(&need.tiles)) {
                continue;
            }
            let before = old_needs
                .iter()
                .find(|n| n.frame == need.frame && n.raster == need.raster)
                .and_then(|n| match self.ready_key(n) {
                    Some(key) => Some(key),
                    None => n.fallback,
                });
            let Some(key) = before else { continue };
            let Some(grid) = self.grid_of(need.frame) else {
                continue;
            };
            let tiles = grid.tiles(key.face_size, false);
            let tick = self.tick;
            let map = self.maps.iter_mut().find(|m| m.key == key);
            if let Some(map) = map.filter(|m| m.edits == need.edits && m.has_all(&tiles)) {
                map.used = tick;
                for tile in &tiles {
                    if let Some(used) = map.tiles.get_mut(tile) {
                        *used = tick;
                    }
                }
                need.fallback = Some(key);
            }
        }
        self.needs = needs;

        // The tiles that no frame needs any more do not wait for the file.
        let in_flight = std::mem::take(&mut self.in_flight);
        self.in_flight = in_flight.into_iter().filter(|r| self.needed(r)).collect();

        // A map that no frame used for a time goes away.
        let tick = self.tick;
        self.maps.retain(|map| tick - map.used <= IDLE_FRAMES);
        self.trim();
    }

    /// Raises the level of the frame with the most tiles until the needs
    /// fit in the budget.
    fn fit_budget(&self, needs: &mut Vec<Need>) {
        loop {
            let mut maps: Vec<(RasterId, u32, u32, u32, Vec<TileKey>)> = Vec::new();
            for need in needs.iter() {
                let found = maps
                    .iter_mut()
                    .find(|(r, l, ..)| *r == need.raster && *l == need.level);
                match found {
                    Some((_, _, _, levels, tiles)) => {
                        *levels = (*levels).max(need.levels());
                        tiles.extend(&need.tiles);
                    }
                    None => maps.push((
                        need.raster,
                        need.level,
                        need.face_size(),
                        need.levels(),
                        need.tiles.clone(),
                    )),
                }
            }
            let bytes: u64 = maps
                .iter_mut()
                .map(|(_, _, face, levels, tiles)| {
                    tiles.sort_unstable();
                    tiles.dedup();
                    map_bytes(*face, *levels, tiles)
                })
                .sum();
            if bytes <= self.budget() {
                return;
            }
            let Some(most) = (0..needs.len()).max_by_key(|&i| needs[i].tiles.len()) else {
                return;
            };
            let need = &mut needs[most];
            need.level += 1;
            if need.level >= need.coarsest {
                needs.remove(most);
                continue;
            }
            let face = need.face_size();
            match self.grid_of(need.frame) {
                Some(grid) => need.tiles = grid.tiles(face, true),
                None => {
                    needs.remove(most);
                }
            }
        }
    }

    fn grid_of(&self, frame: u32) -> Option<Arc<Grid>> {
        if frame == VIEW {
            return self.view.as_ref().map(|(grid, _)| grid.clone());
        }
        let found = self.grids.iter().find(|(id, _, _)| *id == frame);
        found.map(|(_, _, grid)| grid.clone())
    }

    fn map_of(&self, need: &Need) -> Option<&DetailMap> {
        self.maps.iter().find(|m| m.serves(need))
    }

    /// The key of the map of a need, if it has each tile of the need.
    fn ready_key(&self, need: &Need) -> Option<MapKey> {
        let map = self.map_of(need)?;
        map.has_all(&need.tiles).then_some(map.key)
    }

    /// True if a frame needs the tile of a request.
    fn needed(&self, req: &DetailRequest) -> bool {
        let Some(map) = self
            .maps
            .iter()
            .find(|m| m.key.generation == req.generation)
        else {
            return false;
        };
        self.needs
            .iter()
            .any(|n| map.serves(n) && n.tiles.binary_search(&req.key()).is_ok())
    }

    /// Each tile that a frame needs and that the GPU does not have, and
    /// that does not wait for the project file.
    pub fn missing(&self) -> Vec<DetailRequest> {
        let mut out = Vec::new();
        for need in &self.needs {
            let Some(map) = self.map_of(need) else {
                continue;
            };
            for tile in &need.tiles {
                if map.tiles.contains_key(tile) {
                    continue;
                }
                let req = map.request(*tile);
                if !out.contains(&req) && !self.in_flight.contains(&req) {
                    out.push(req);
                }
            }
        }
        out
    }

    /// Marks requests as waiting for the project file.
    pub fn start(&mut self, reqs: &[DetailRequest]) {
        self.in_flight.extend_from_slice(reqs);
    }

    /// The number of requests that wait for the project file.
    pub fn in_flight(&self) -> usize {
        self.in_flight.len()
    }

    /// True if a request waits for the project file and a frame needs it.
    pub fn wants(&self, req: &DetailRequest) -> bool {
        self.in_flight.contains(req)
    }

    /// Takes a request from the list of the requests that wait for the
    /// project file. Returns `false` if it was not there.
    pub fn finish(&mut self, req: &DetailRequest) -> bool {
        let before = self.in_flight.len();
        self.in_flight.retain(|r| r != req);
        before != self.in_flight.len()
    }

    /// Puts the texels of one tile into its detail map: level 0 and the
    /// block of each higher level under it, as `detail_tile` makes them.
    /// `None`: each texel has the base level.
    pub fn store(&mut self, req: &DetailRequest, data: Option<Vec<Vec<u16>>>, link: Option<&Link>) {
        let budget = self.budget();
        let tick = self.tick;
        let others: u64 = self
            .maps
            .iter()
            .filter(|m| m.key.generation != req.generation)
            .map(DetailMap::bytes)
            .sum();
        let Some(map) = self
            .maps
            .iter_mut()
            .find(|m| m.key.generation == req.generation)
        else {
            return;
        };
        let key = req.key();
        if map.tiles.contains_key(&key) {
            return;
        }
        // A new tile that makes the pool grow over the budget takes the
        // place of the oldest tile that no frame needs.
        let new_parents = (1..).zip(&map.parents);
        let grows = 1 + new_parents
            .filter(|(k, parents)| !parents.contains_key(&parent(key, *k)))
            .count();
        while map.held() + grows > map.peak {
            let tile = tile_size(map.key.face_size);
            let after = table_bytes(map.key.face_size, tile, map.levels)
                + pool_bytes(map.held() + grows, tile);
            if others + after <= budget {
                break;
            }
            let oldest = map
                .tiles
                .iter()
                .filter(|(_, used)| **used < tick)
                .min_by_key(|(_, used)| **used)
                .map(|(t, _)| *t);
            match oldest {
                Some(t) if t != key => map.release(t, link),
                _ => break,
            }
        }
        if let (Some(link), Some(data)) = (link, data) {
            let face = req.face as u32;
            for ((level, rect), data) in (0..).zip(level_rects(req)).zip(data) {
                link.push(
                    map.key,
                    Op::UploadLevel {
                        level,
                        face,
                        rect,
                        data,
                    },
                );
            }
        }
        map.tiles.insert(key, tick);
        for (k, parents) in (1..).zip(&mut map.parents) {
            *parents.entry(parent(key, k)).or_insert(0) += 1;
        }
        map.peak = map.peak.max(map.held());
    }

    /// Takes whole maps that no frame uses now from the GPU while the maps
    /// hold more memory than the budget, the oldest first.
    fn trim(&mut self) {
        let budget = self.budget();
        loop {
            let bytes: u64 = self.maps.iter().map(DetailMap::bytes).sum();
            if bytes <= budget {
                return;
            }
            let idle = self
                .maps
                .iter()
                .enumerate()
                .filter(|(_, m)| m.used < self.tick);
            let Some((at, _)) = idle.min_by_key(|(_, m)| m.used) else {
                return;
            };
            self.maps.remove(at);
        }
    }

    /// Counts one frame. With no `want_frames` for a time, the needs of the
    /// frames go away, and with no `want_view` for a time, the needs of the
    /// view go away. With neither, each map goes away.
    pub fn idle_frame(&mut self) {
        self.idle += 1;
        self.view_idle += 1;
        let frames = self.idle > IDLE_FRAMES;
        let view = self.view_idle > IDLE_FRAMES;
        if frames && view {
            self.clear();
        } else if frames {
            self.frames.clear();
            self.frame_shown.clear();
            self.needs.retain(|n| n.frame == VIEW);
            self.coarser.retain(|&f| f == VIEW);
        } else if view {
            self.view = None;
            self.needs.retain(|n| n.frame != VIEW);
            self.coarser.retain(|&f| f != VIEW);
        }
    }

    /// Takes each map and each need.
    pub fn clear(&mut self) {
        self.maps.clear();
        self.needs.clear();
        self.in_flight.clear();
        self.frames.clear();
        self.frame_shown.clear();
        self.view = None;
        self.coarser.clear();
    }

    /// True if the last `want_frames` had a frame, or, for `VIEW`, if the
    /// view has needs.
    fn has(&self, frame: u32) -> bool {
        match frame {
            VIEW => self.view.is_some(),
            _ => self.frames.contains(&frame),
        }
    }

    /// True if a frame of the last `want_frames`, or the view for `VIEW`,
    /// reads each raster layer at the level that its pixels need.
    pub fn fits(&self, frame: u32) -> bool {
        self.has(frame) && !self.coarser.contains(&frame)
    }

    /// The detail map that a frame draws a raster layer from. `None`: the
    /// frame draws the copy.
    pub fn source(&self, frame: u32, raster: RasterId) -> Option<MapKey> {
        let need = self
            .needs
            .iter()
            .find(|n| n.frame == frame && n.raster == raster)?;
        self.ready_key(need).or(need.fallback)
    }

    /// True if each tile that a frame of the last `want_frames`, or the view
    /// for `VIEW`, needs is on the GPU. `false` for a frame that the last
    /// `want_frames` did not have.
    pub fn ready(&self, frame: u32) -> bool {
        let mut needs = self.needs.iter().filter(|n| n.frame == frame);
        self.has(frame) && needs.all(|n| self.ready_key(n).is_some())
    }

    /// True while a frame waits for tiles.
    pub fn loading(&self) -> bool {
        self.needs.iter().any(|n| self.ready_key(n).is_none())
    }

    /// The key of each detail map on the GPU.
    pub fn keys(&self) -> Vec<MapKey> {
        self.maps.iter().map(|map| map.key).collect()
    }

    /// The memory of the detail maps on the GPU, in bytes, by the estimate.
    pub fn bytes(&self) -> u64 {
        self.maps.iter().map(DetailMap::bytes).sum()
    }

    /// The level of the detail map that a frame needs for a raster layer.
    /// `None`: the frame reads the copy.
    pub fn level(&self, frame: u32, raster: RasterId) -> Option<u32> {
        let need = self
            .needs
            .iter()
            .find(|n| n.frame == frame && n.raster == raster);
        need.map(|n| n.level)
    }

    /// The tiles that a frame needs for a raster layer.
    pub fn tiles(&self, frame: u32, raster: RasterId) -> Vec<TileKey> {
        let need = self
            .needs
            .iter()
            .find(|n| n.frame == frame && n.raster == raster);
        need.map(|n| n.tiles.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use vale_terrain::next_level;

    use super::*;

    const RASTER: RasterId = RasterId(7);

    #[test]
    fn a_tile_from_the_main_memory_has_the_reduced_texels_and_their_next_levels() {
        let n = 1024;
        let mut map = Heightmap::new(n, 1000);
        for y in 0..600 {
            for x in 0..700 {
                map.set(2, x, y, ((x * 31 + y * 17) % 5000) as u16 * 13);
            }
        }
        let level = 1;
        let size = (n >> level) as u32;
        let rect = TexelRect {
            x0: 256,
            y0: 0,
            x1: 512,
            y1: 256,
        };
        let req = DetailRequest {
            raster: RASTER,
            generation: 1,
            level,
            levels: 3,
            face_size: size,
            full_face_size: n as u32,
            face: 2,
            column: 1,
            row: 0,
            rect,
            source: TexelRect {
                x0: 512,
                y0: 0,
                x1: 1024,
                y1: 512,
            },
        };
        let levels = detail_tile(&map, &req);
        assert_eq!(levels.len(), 3);
        let mut want = Vec::new();
        map.read_reduced(2, rect, 2, &mut want);
        assert_eq!(levels[0], want);

        // The block of each level is that of the same level of the whole
        // face.
        let all = TexelRect {
            x0: 0,
            y0: 0,
            x1: size as usize,
            y1: size as usize,
        };
        let mut face = Vec::new();
        map.read_reduced(2, all, 2, &mut face);
        let mut side = size as usize;
        for (k, got) in levels.iter().enumerate().skip(1) {
            face = next_level(&face, side);
            side /= 2;
            let (x0, x1, y1) = (256 >> k, 512 >> k, 256 >> k);
            let want: Vec<u16> = (0..y1)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .map(|(x, y)| face[y * side + x])
                .collect();
            assert_eq!(*got, want, "level {k}");
        }
        assert_eq!(req.source_tiles(256), (2..4, 0..2));
    }

    #[test]
    fn the_tiles_around_a_tile_are_the_8_tiles_next_to_it() {
        // 16 tiles on each side of a face.
        let (face_size, tile) = (4096, 256);
        let mut inside: Vec<TileKey> = around((2, 5, 9), face_size, tile).collect();
        inside.sort_unstable();
        let mut want = Vec::new();
        for col in 4..=6 {
            for row in 8..=10 {
                want.push((2, col, row));
            }
        }
        assert_eq!(inside, want);

        // At the edge of the face, 3 of the tiles are on the next face.
        let mut edge: Vec<TileKey> = around((2, 15, 9), face_size, tile).collect();
        edge.sort_unstable();
        edge.dedup();
        assert_eq!(edge.len(), 9, "{edge:?}");
        assert_eq!(edge.iter().filter(|(f, ..)| *f == 2).count(), 6, "{edge:?}");
    }

    #[test]
    fn the_margin_holds_the_tiles_around_the_tiles_under_the_grid() {
        // A small grid about the middle of face 0.
        let middle = face_dir(0, 0.0, 0.0);
        let (u, v) = ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        let grid = Grid::from_fn([256, 256], |x, y| {
            let (a, b) = ((x - 128.0) * 2e-4, (y - 128.0) * 2e-4);
            Some(normalize(add(middle, add(scale(u, a), scale(v, b)))))
        });
        let face_size = 65536;
        let tiles = grid.tiles(face_size, false);
        assert!(!tiles.is_empty());
        let margin = grid.tiles(face_size, true);
        let mut want: Vec<TileKey> = (tiles.iter())
            .flat_map(|&t| around(t, face_size, tile_size(face_size)))
            .collect();
        want.sort_unstable();
        want.dedup();
        assert_eq!(margin, want);
        assert!(tiles.iter().all(|t| margin.contains(t)));
        assert!(margin.len() > tiles.len());
    }

    /// A frame that shows one tile of face 0 at level 0 of a heightmap
    /// with faces of `full_face` texels, as the grid of `Details`.
    fn shown(full_face: u32, lod: f64, coarse: f64) -> (Arc<Grid>, Shown) {
        let middle = face_dir(0, 0.0, 0.0);
        let (u, v) = ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        let grid = Grid::from_fn([256, 256], |x, y| {
            let (a, b) = ((x - 128.0) * 2e-5, (y - 128.0) * 2e-5);
            Some(normalize(add(middle, add(scale(u, a), scale(v, b)))))
        });
        let shown = Shown {
            frame: VIEW,
            raster: RASTER,
            full_face,
            copy_face: full_face / 16,
            base: 0,
            edits: 1,
            lod,
            coarse,
        };
        (Arc::new(grid), shown)
    }

    #[test]
    fn a_detail_map_for_a_coarser_sea_floor_holds_the_levels_up_to_it() {
        let (grid, land) = shown(8192, 0.0, 0.0);
        let mut details = Details::default();
        let mut generations = 0;
        details.want_view(grid.clone(), &[land], None, &mut generations);
        assert_eq!(details.level(VIEW, RASTER), Some(0));
        let kinds: Vec<MapKind> = details.keys().iter().map(|k| k.kind).collect();
        assert_eq!(
            kinds,
            [MapKind::Detail {
                level: 0,
                levels: 2
            }]
        );

        // The sea floor is 3.5 levels coarser than the land.
        let sea = Shown {
            coarse: 3.5,
            ..land
        };
        details.want_view(grid, &[sea], None, &mut generations);
        let reqs = details.missing();
        assert!(!reqs.is_empty());
        assert!(reqs.iter().all(|r| r.level == 0 && r.levels == 5));
        let kinds: Vec<MapKind> = details.keys().iter().map(|k| k.kind).collect();
        assert!(kinds.contains(&MapKind::Detail {
            level: 0,
            levels: 5
        }));

        // Each tile has the blocks of each level, and the map counts the
        // tiles of each level.
        for req in &reqs {
            details.store(req, None, None);
        }
        assert!(details.ready(VIEW));
        let map = details.maps.iter().find(|m| m.levels == 5).unwrap();
        assert_eq!(map.parents.len(), 4);
        for (k, parents) in (1..).zip(&map.parents) {
            let mut want: Vec<TileKey> = map.tiles.keys().map(|&t| parent(t, k)).collect();
            want.sort_unstable();
            want.dedup();
            assert_eq!(parents.len(), want.len(), "level {k}");
        }
    }

    #[test]
    fn a_tile_of_a_higher_level_goes_with_its_last_tile_of_level_0() {
        let (grid, shown) = shown(8192, 0.0, 3.0);
        let mut details = Details::default();
        let mut generations = 0;
        details.want_view(grid, &[shown], None, &mut generations);
        for req in details.missing() {
            details.store(&req, None, None);
        }
        let map = &mut details.maps[0];
        assert_eq!(map.levels, 4);
        let tiles: Vec<TileKey> = map.tiles.keys().copied().collect();
        for (i, t) in tiles.iter().enumerate() {
            map.release(*t, None);
            let left = &tiles[i + 1..];
            for (k, parents) in (1..).zip(&map.parents) {
                let mut want: Vec<TileKey> = left.iter().map(|&t| parent(t, k)).collect();
                want.sort_unstable();
                want.dedup();
                let mut got: Vec<TileKey> = parents.keys().copied().collect();
                got.sort_unstable();
                assert_eq!(got, want, "level {k}");
            }
        }
        assert_eq!(map.held(), 0);
    }

    #[test]
    fn the_levels_of_a_detail_map_stay_inside_the_margin() {
        assert_eq!(detail_levels(8192, 0, 0.0), 2);
        assert_eq!(detail_levels(8192, 2, 2.5), 2);
        assert_eq!(detail_levels(8192, 2, 4.2), 4);
        // The band edges of level 5 read up to 160 texels from a pixel, within
        // the margin of one tile of 256 texels.
        assert_eq!(detail_levels(8192, 0, 12.0), 6);
        assert_eq!(detail_levels(8192, 0, f64::NAN), 2);
    }
}
