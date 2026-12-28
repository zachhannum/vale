//! The raster layers of the globe and their reduced copies.

use std::sync::Arc;

use vale_globe::detail;
use vale_globe::gpu::{Changes, MapKey, Uploads};
use vale_store::RasterId;
use vale_terrain::{ChannelMap, FACES, Heightmap, Pyramid, TexelRect, reduced_face_size};

use super::rivers::Rivers;
use super::{DISPLAY_CAP, LoadBlock};

/// The reduced copy of a raster layer on the GPU. The globe draws it.
pub(super) struct DisplayCopy {
    pub(super) key: MapKey,
    /// The changed texels that wait for the copy.
    pub(super) uploads: Uploads,
    /// The copy got each texel one time. The globe does not draw a copy
    /// before that.
    pub(super) loaded: bool,
}

impl DisplayCopy {
    /// The number of texels of the heightmap along one side of a texel of
    /// the copy.
    fn factor(&self, map: &Heightmap) -> usize {
        let factor = map.face_size().div_ceil(self.key.face_size as usize);
        factor.max(1).next_power_of_two()
    }

    /// Adds the changes of the heightmap of the layer.
    pub(super) fn add(&mut self, map: &Heightmap, changes: &Changes, budget: usize) {
        let factor = self.factor(map);
        if changes.reset {
            let side = self.key.face_size as usize;
            let all = TexelRect {
                x0: 0,
                y0: 0,
                x1: side,
                y1: side,
            };
            self.uploads.restart();
            for face in 0..FACES {
                self.uploads.add(face, all, factor, budget, true);
            }
        } else {
            for &(face, rect) in &changes.rects {
                self.add_rect(map, face, rect, budget);
            }
        }
    }

    /// Adds changed texels of the heightmap of the layer.
    fn add_rect(&mut self, map: &Heightmap, face: usize, rect: TexelRect, budget: usize) {
        let factor = self.factor(map);
        self.uploads
            .add(face, rect.reduced(factor), factor, budget, false);
    }
}

/// The rivers of a visible height layer that the brush does not paint.
pub(super) struct LayerRivers {
    pub(super) rivers: Rivers,
    /// The newest channel map of the layer.
    pub(super) channels: Option<Arc<ChannelMap>>,
    /// The GPU has `channels`.
    pub(super) sent: bool,
}

/// A raster layer of the world.
///
/// The brush layer has its whole heightmap in `Globe::map`. Each other
/// layer has its whole heightmap here, or only its reduced heightmap. The
/// project file then holds the tiles of the whole heightmap.
pub(super) struct Layer {
    pub(super) id: RasterId,
    pub(super) height: bool,
    /// Texels on one edge of a face of the whole heightmap.
    pub(super) face_size: usize,
    /// The whole heightmap. `None`: the brush paints the layer, or the
    /// project file holds the tiles.
    pub(super) full: Option<Heightmap>,
    /// The heightmap at a face size of `DISPLAY_CAP` or less, for a layer
    /// with a larger face. The picture, the rivers, and the readout of a
    /// layer that the brush does not paint come from it. `None`: the whole
    /// heightmap is not larger, and it does that work.
    pub(super) reduced: Option<Heightmap>,
    /// `Some`: the layer is visible.
    pub(super) copy: Option<DisplayCopy>,
    /// The copy before `copy`. The globe draws it until `copy` has each
    /// texel.
    pub(super) old_copy: Option<MapKey>,
    /// `Some`: the layer is a visible height layer that the brush does not
    /// paint.
    pub(super) rivers: Option<LayerRivers>,
    /// The number of the texels, from `detail::next_edits`.
    pub(super) edits: u64,
    /// The heightmap gets its tiles from the file in blocks, and holds
    /// the base level where no block came yet.
    pub(super) loading: bool,
}

/// The number of texels of a heightmap along one side of a texel of its
/// reduced heightmap.
fn reduction(face_size: usize, reduced: &Heightmap) -> usize {
    let factor = face_size.div_ceil(reduced.face_size());
    factor.max(1).next_power_of_two()
}

/// The smooth levels of a copy of `map` on the GPU with a face of
/// `face_size` texels. The copy has the texels that `Uploads::send` sends.
pub(super) fn copy_pyramid(map: &Heightmap, face_size: u32) -> Pyramid {
    let factor = map.face_size().div_ceil(face_size as usize).max(1);
    let factor = factor.next_power_of_two();
    if factor == 1 {
        return Pyramid::new(map);
    }
    let mut copy = Heightmap::new(face_size as usize, map.base());
    copy.set_undo_steps(false);
    let mut data = Vec::new();
    for (face, rect) in map.allocated_rects() {
        let rect = rect.reduced(factor);
        data.clear();
        map.read_reduced(face, rect, factor, &mut data);
        copy.store_rect(face, rect, &data);
    }
    Pyramid::new(&copy)
}

/// The reduced heightmap of a whole heightmap with a face larger than
/// `DISPLAY_CAP`.
pub fn reduce_map(full: &Heightmap) -> Heightmap {
    let size = reduced_face_size(full.face_size() as u32, DISPLAY_CAP) as usize;
    let mut reduced = Heightmap::new(size, full.base());
    reduced.set_undo_steps(false);
    reduced.bands = full.bands.clone();
    let factor = reduction(full.face_size(), &reduced);
    let mut data = Vec::new();
    for (face, rect) in full.allocated_rects() {
        let rect = rect.reduced(factor);
        data.clear();
        full.read_reduced(face, rect, factor, &mut data);
        reduced.store_rect(face, rect, &data);
    }
    reduced.clear_changes();
    reduced
}

/// The texels of a reduced heightmap under one tile of the whole heightmap,
/// with their rectangle. `pixels` has the tile row by row, with `tile` texels
/// in a row. `None`: each texel of the tile has the level `base`. The whole
/// heightmap has `face_size` texels along one side of a face, and a reduced
/// texel is the mean of `factor` by `factor` of them.
pub fn reduce_tile(
    pixels: Option<&[u16]>,
    base: u16,
    tile: usize,
    face_size: usize,
    factor: usize,
    column: usize,
    row: usize,
) -> Option<(TexelRect, Vec<u16>)> {
    let (x0, y0) = (column * tile, row * tile);
    if x0 >= face_size || y0 >= face_size {
        return None;
    }
    let (x1, y1) = ((x0 + tile).min(face_size), (y0 + tile).min(face_size));
    let rect = TexelRect { x0, y0, x1, y1 }.reduced(factor);
    let mut out = Vec::with_capacity((rect.x1 - rect.x0) * (rect.y1 - rect.y0));
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            let Some(pixels) = pixels else {
                out.push(base);
                continue;
            };
            // The mean of the texels of the face in one block.
            let (sx0, sx1) = (x * factor, ((x + 1) * factor).min(face_size));
            let (sy0, sy1) = (y * factor, ((y + 1) * factor).min(face_size));
            let mut sum = 0u64;
            for sy in sy0..sy1 {
                let at = (sy - y0) * tile;
                let texels = &pixels[at + sx0 - x0..at + sx1 - x0];
                sum += texels.iter().map(|level| u64::from(*level)).sum::<u64>();
            }
            let count = ((sx1 - sx0) * (sy1 - sy0)) as u64;
            out.push(((sum + count / 2) / count) as u16);
        }
    }
    Some((rect, out))
}

impl Layer {
    pub(super) fn new(id: RasterId, height: bool, face_size: usize) -> Layer {
        Layer {
            id,
            height,
            face_size,
            full: None,
            reduced: None,
            copy: None,
            old_copy: None,
            rivers: None,
            edits: detail::next_edits(),
            loading: false,
        }
    }

    /// The heightmap of the picture of the layer. `brush` is the heightmap
    /// that the brush paints.
    pub(super) fn display<'a>(&'a self, brush: &'a Heightmap) -> &'a Heightmap {
        let own = self.reduced.as_ref().or(self.full.as_ref());
        own.unwrap_or(brush)
    }

    /// Takes the changes of the whole heightmap of the layer to its reduced
    /// heightmap, to its copy on the GPU, and to its rivers. `brush` is the
    /// heightmap that the brush paints, if that is the whole heightmap of
    /// this layer.
    pub(super) fn changed(&mut self, brush: Option<&Heightmap>, changes: &Changes, budget: usize) {
        if changes.reset || !changes.rects.is_empty() {
            self.edits = detail::next_edits();
        }
        let Some(full) = brush.or(self.full.as_ref()) else {
            return;
        };
        let Some(reduced) = &mut self.reduced else {
            return Layer::display_changed(&mut self.copy, &mut self.rivers, full, changes, budget);
        };
        if reduced.bands != full.bands {
            reduced.bands = full.bands.clone();
        }
        if !changes.reset && changes.rects.is_empty() {
            return;
        }
        let mut display = Changes {
            reset: changes.reset,
            rects: Vec::new(),
        };
        if changes.reset {
            *reduced = reduce_map(full);
        } else {
            let factor = reduction(full.face_size(), reduced);
            let mut data = Vec::new();
            for &(face, rect) in &changes.rects {
                let rect = rect.reduced(factor);
                data.clear();
                full.read_reduced(face, rect, factor, &mut data);
                reduced.store_rect(face, rect, &data);
                display.rects.push((face, rect));
            }
        }
        Layer::display_changed(&mut self.copy, &mut self.rivers, reduced, &display, budget);
    }

    /// Takes the changes of the heightmap of the picture to the copy on the
    /// GPU and to the rivers.
    pub(super) fn display_changed(
        copy: &mut Option<DisplayCopy>,
        rivers: &mut Option<LayerRivers>,
        map: &Heightmap,
        changes: &Changes,
        budget: usize,
    ) {
        if !changes.reset && changes.rects.is_empty() {
            return;
        }
        if let Some(copy) = copy {
            copy.add(map, changes, budget);
        }
        if let Some(rivers) = rivers {
            if changes.reset {
                rivers.rivers.rebuild(map);
            }
            for &(face, rect) in changes.rects.iter().filter(|_| !changes.reset) {
                rivers.rivers.update(map, face, rect);
            }
            rivers.rivers.request();
        }
    }

    /// Puts one tile of the whole heightmap from the project file into the
    /// reduced heightmap. `pixels` is `None` if the file has no such tile.
    pub(super) fn restore_tile(
        &mut self,
        column: usize,
        row: usize,
        face: usize,
        pixels: Option<&[u16]>,
        budget: usize,
    ) {
        let Some(reduced) = &mut self.reduced else {
            return;
        };
        self.edits = detail::next_edits();
        let tile = reduced.tile_size();
        let factor = reduction(self.face_size, reduced);
        let base = reduced.base();
        let block = reduce_tile(pixels, base, tile, self.face_size, factor, column, row);
        let Some((rect, data)) = block else {
            return;
        };
        reduced.store_rect(face, rect, &data);
        let changes = Changes {
            reset: false,
            rects: vec![(face, rect)],
        };
        Layer::display_changed(&mut self.copy, &mut self.rivers, reduced, &changes, budget);
    }

    /// Puts one block from the file into the heightmap of a layer that
    /// loads. A tile goes into the whole heightmap, and a rectangle goes
    /// into the reduced heightmap. Neither is marked for a save.
    pub(super) fn load_block(&mut self, block: &LoadBlock, budget: usize) {
        match (block, &mut self.full, &mut self.reduced) {
            (
                LoadBlock::Tile {
                    face,
                    column,
                    row,
                    pixels,
                },
                Some(full),
                None,
            ) => {
                full.load_tile(*face, *column, *row, pixels);
            }
            (
                LoadBlock::Rock {
                    face,
                    column,
                    row,
                    blob,
                },
                Some(full),
                None,
            ) => {
                full.load_rock_tile((*face, *column, *row), Some(Arc::clone(blob)));
            }
            (LoadBlock::Rect { face, rect, data }, None, Some(reduced)) => {
                reduced.store_rect(*face, *rect, data);
                let changes = Changes {
                    reset: false,
                    rects: vec![(*face, *rect)],
                };
                Layer::display_changed(&mut self.copy, &mut self.rivers, reduced, &changes, budget);
            }
            _ => {}
        }
    }
}
