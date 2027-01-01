//! The raster layers, the stack, the masks, and the smoothing of the globe.

use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

use eframe::egui_wgpu::{self, wgpu};
use vale_globe::flat::FlatView;
use vale_globe::gpu::{Changes, LayerKey, MapKey, MapKind, Uploads};
use vale_globe::math::V3;
use vale_globe::view::GlobeView;
use vale_globe::{detail, gpu};
use vale_store::{ImageId, LayerId, RasterDisplay, RasterId, Smoothing};
use vale_terrain::{Bands, Elevation, FACES, Heightmap, reduced_cap, reduced_face_size};

use super::draw::{PictureLayer, RasterMask, StackItem};
use super::layer::{DisplayCopy, Layer, LayerRivers, copy_pyramid, reduce_map};
use super::rivers::Rivers;
use super::stops::{Lod, edge_stops, sea_of};
use super::{
    DISPLAY_CAP, DISPLAY_CAP_MIN, Globe, LoadBlock, NO_MAP, WorldView, start_level, vtiles,
};

impl Globe {
    /// The heightmap of a globe with no raster layer.
    fn empty_map(&self) -> Heightmap {
        Heightmap::new(self.new_face_size, start_level(Elevation::default()))
    }

    /// Makes the globe that of a new world: no raster layer, an empty
    /// heightmap with no undo step, and the first views.
    pub fn clear(&mut self) {
        self.details.clear();
        self.layers.clear();
        self.images.clear();
        self.raster = None;
        self.height = true;
        self.pending = None;
        self.set_map(self.empty_map());
        self.sync_copies();
        self.view = GlobeView::centered(15.0, 25.0);
        self.flat = FlatView::default();
    }

    /// The raster layer that the brush paints.
    pub fn raster(&self) -> Option<RasterId> {
        self.raster
    }

    /// True if the values of the heightmap that the brush paints are
    /// heights in meters. The sea, the rivers, and the brush modes that
    /// need them are for such a heightmap only.
    pub fn is_height(&self) -> bool {
        self.height
    }

    pub(super) fn layer(&self, id: RasterId) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.id == id)
    }

    fn layer_mut(&mut self, id: RasterId) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|layer| layer.id == id)
    }

    /// Adds the whole heightmap of a raster layer. The globe draws the layer
    /// when it is in the list of `set_stack`, and the brush paints it after
    /// `activate`. `height`: the unit of the layer is the meter. Returns
    /// `false` if the device cannot show the heightmap. The globe then does
    /// not hold it.
    pub fn add_raster(&mut self, id: RasterId, mut map: Heightmap, height: bool) -> bool {
        if map.face_size() > self.max_face_size {
            return false;
        }
        self.remove_raster(id);
        map.set_undo_steps(self.memory_undo);
        let mut layer = Layer::new(id, height, map.face_size());
        if map.face_size() > DISPLAY_CAP as usize {
            layer.reduced = Some(reduce_map(&map));
        }
        layer.full = Some(map);
        self.layers.push(layer);
        true
    }

    /// Adds a raster layer with its reduced heightmap. The project file
    /// holds the tiles of the whole heightmap, which has `face_size` texels
    /// along one side of a face. `give_full` gives the whole heightmap when
    /// the brush needs it. Returns `false` if the device cannot show the
    /// whole heightmap.
    pub fn add_reduced(
        &mut self,
        id: RasterId,
        mut reduced: Heightmap,
        face_size: usize,
        height: bool,
    ) -> bool {
        if face_size > self.max_face_size {
            return false;
        }
        self.remove_raster(id);
        reduced.set_undo_steps(false);
        let mut layer = Layer::new(id, height, face_size);
        layer.reduced = Some(reduced);
        self.layers.push(layer);
        true
    }

    /// Removes the heightmap of a raster layer. If the brush paints it, a
    /// stroke or an import that runs ends with no result, and the brush then
    /// paints no raster layer.
    pub fn remove_raster(&mut self, id: RasterId) {
        if self.fitting() == Some(id) {
            self.cancel_fit();
        }
        if self.pending == Some(Some(id)) {
            self.pending = None;
        }
        if self.raster == Some(id) {
            self.pending = None;
            self.switch(None);
        }
        self.layers.retain(|layer| layer.id != id);
        if let Some(stack) = &mut self.stack {
            stack.retain(|item| !matches!(item, StackItem::Raster { id: of, .. } if *of == id));
        }
        self.set_paintable(self.paint_wanted);
    }

    /// Makes a raster layer the one that the brush paints. `None`: the
    /// brush paints no raster layer. A stroke or an import that runs ends
    /// first, and the layer changes after it. If the globe has only the
    /// reduced heightmap of the layer, the layer changes after `give_full`.
    /// Returns `false` if the globe does not hold the layer.
    pub fn activate(&mut self, id: Option<RasterId>) -> bool {
        if id == self.raster {
            self.pending = None;
        } else if id.is_some_and(|id| !self.holds(id)) {
            return false;
        } else if self.switch_blocked() || self.needs_full(id) {
            self.pending = Some(id);
        } else {
            self.switch(id);
        }
        self.set_paintable(self.paint_wanted);
        true
    }

    /// Takes the whole heightmap from the brush, while the app shows a
    /// workspace where the brush does not paint. The heightmap goes back to
    /// its raster layer, and the copy on the GPU goes away. After a save,
    /// `release_saved` takes the heightmap from the main memory.
    pub fn rest(&mut self) {
        if self.resting.is_some() {
            return;
        }
        self.resting = Some(self.pending.unwrap_or(self.raster));
        self.activate(None);
    }

    /// Gives the brush the raster layer that it painted before `rest`.
    /// If the main memory no longer has the whole heightmap of the layer,
    /// `load_request` asks for it.
    pub fn wake(&mut self) {
        let Some(id) = self.resting.take() else {
            return;
        };
        let id = id.filter(|id| self.holds(*id));
        if id.is_some() {
            self.activate(id);
        }
    }

    /// True if the GPU keeps a copy of the whole heightmap of the brush.
    pub fn has_full_copy(&self) -> bool {
        self.full.is_some()
    }

    /// True between `rest` and `wake`.
    pub fn is_resting(&self) -> bool {
        self.resting.is_some()
    }

    /// Tells the globe if the app wants the brush to paint the raster layer
    /// of the last `activate`.
    pub fn set_paintable(&mut self, paintable: bool) {
        self.paint_wanted = paintable;
        // With no heightmap for the brush, the brush paints nothing.
        self.paintable = paintable && self.pending.is_none() && self.full.is_some();
    }

    /// True while a stroke or an import of `map` is not complete.
    pub(super) fn switch_blocked(&self) -> bool {
        let import = self.import.is_some() && self.import_target == self.raster;
        let fit = self.fitting.is_some();
        self.stroke.is_some() || !self.inputs.is_empty() || self.test.is_some() || import || fit
    }

    /// True if the globe does not have the whole heightmap of the layer,
    /// or the layer loads.
    fn needs_full(&self, id: Option<RasterId>) -> bool {
        let layer = id.and_then(|id| self.layer(id));
        layer.is_some_and(|layer| layer.full.is_none() || layer.loading)
    }

    /// The raster layer that waits for its whole heightmap from the project
    /// file, with its face size, before the brush can paint it. `None`
    /// while a stroke or an import runs.
    pub fn load_request(&self) -> Option<(RasterId, usize)> {
        let id = self.pending.flatten().filter(|_| !self.switch_blocked())?;
        let layer = self
            .layer(id)
            .filter(|layer| layer.full.is_none() && !layer.loading)?;
        Some((id, layer.face_size))
    }

    /// Gives the whole heightmap of a raster layer from the project file.
    pub fn give_full(&mut self, id: RasterId, mut map: Heightmap) {
        let memory_undo = self.memory_undo;
        if let Some(layer) = self
            .layer_mut(id)
            .filter(|l| l.face_size == map.face_size())
        {
            // The reduced heightmap and its copy on the GPU already have
            // these texels.
            map.take_reset();
            map.take_dirty();
            map.set_undo_steps(memory_undo);
            layer.full = Some(map);
            self.forget_fields();
        }
        self.switch_if_idle();
    }

    /// Keeps the raster layer that the brush paints, and not the one that
    /// waits.
    pub fn cancel_activation(&mut self) {
        self.pending = None;
        self.set_paintable(self.paint_wanted);
    }

    /// True if a raster layer other than the brush layer has its whole
    /// heightmap and its reduced heightmap in memory.
    pub fn has_spare(&self) -> bool {
        let spare = |layer: &Layer| layer.full.is_some() && layer.reduced.is_some();
        self.layers.iter().any(spare)
    }

    /// Takes the whole heightmap from the main memory for each raster layer
    /// that has a reduced heightmap, that the brush does not paint, and
    /// that has no change that the project file does not hold. Call this
    /// only with a project file.
    pub fn release_saved(&mut self) {
        self.sync_maps();
        let waits = self.pending.flatten();
        for layer in &mut self.layers {
            let saved = layer.full.as_ref().is_some_and(|map| !map.has_changes());
            if saved && layer.reduced.is_some() && Some(layer.id) != waits {
                layer.full = None;
            }
        }
    }

    /// Makes the raster layer that waits the one that the brush paints,
    /// after the end of the stroke and of the import.
    pub(super) fn switch_if_idle(&mut self) {
        let free = |id: &Option<RasterId>| !self.switch_blocked() && !self.needs_full(*id);
        if let Some(id) = self.pending.filter(free) {
            self.switch(id);
            self.set_paintable(self.paint_wanted);
        }
        if let Some(kind) = self.test_wanted.filter(|_| self.pending.is_none()) {
            self.test_wanted = None;
            self.start_stroke_test(kind);
        }
    }

    /// Changes the raster layer that the brush paints. A stroke that runs
    /// ends with no result.
    fn switch(&mut self, id: Option<RasterId>) {
        self.pending = None;
        let next = match id {
            Some(id) => {
                let layer = self.layer_mut(id);
                let Some((map, height)) = layer.and_then(|l| Some((l.full.take()?, l.height)))
                else {
                    return;
                };
                (map, height)
            }
            None => (self.empty_map(), true),
        };
        // The stroke has the undo entry of the old heightmap.
        self.map.cancel_stroke();
        self.sync_maps();
        let old = std::mem::replace(&mut self.map, next.0);
        let channels = self.channels.take();
        if let Some(layer) = self.raster.and_then(|id| self.layer_mut(id)) {
            layer.full = Some(old);
        }
        let last = self.raster;
        (self.raster, self.height) = (id, next.1);
        if self.import_target != id {
            self.import = None;
        }
        self.reset_state();
        self.begin_full();
        self.request_rivers();
        // The layer that the brush painted keeps its rivers.
        self.sync_rivers();
        let rivers = last.and_then(|id| self.layer_mut(id));
        if let Some(rivers) = rivers.and_then(|layer| layer.rivers.as_mut()) {
            rivers.channels = channels;
            rivers.sent = false;
        }
    }

    /// The ID of each raster layer that the globe holds.
    pub fn rasters(&self) -> Vec<RasterId> {
        self.layers.iter().map(|layer| layer.id).collect()
    }

    /// True if the list of layers has the raster layer, so the globe draws
    /// it.
    pub fn draws(&self, id: RasterId) -> bool {
        let stack = self.stack.as_deref().unwrap_or_default();
        let found =
            |item: &StackItem| matches!(item, StackItem::Raster { id: of, .. } if *of == id);
        stack.iter().any(found) && self.source(id).is_some()
    }

    /// True if the globe holds the raster layer.
    pub fn holds(&self, id: RasterId) -> bool {
        self.layer(id).is_some()
    }

    /// The whole heightmap of a raster layer. `None`: the globe does not
    /// hold the layer, the project file holds its tiles, or the layer
    /// loads.
    pub fn raster_map(&self, id: RasterId) -> Option<&Heightmap> {
        if self.raster == Some(id) {
            return Some(&self.map);
        }
        let layer = self.layer(id).filter(|layer| !layer.loading);
        layer.and_then(|layer| layer.full.as_ref())
    }

    /// The whole heightmap of a raster layer. A change goes to the GPU in
    /// the next frame.
    pub fn raster_map_mut(&mut self, id: RasterId) -> Option<&mut Heightmap> {
        if self.raster == Some(id) {
            return Some(&mut self.map);
        }
        let layer = self.layer_mut(id).filter(|layer| !layer.loading);
        layer.and_then(|layer| layer.full.as_mut())
    }

    /// The heightmap of the picture of a raster layer: the whole heightmap
    /// of a layer with a face of `DISPLAY_CAP` or less, or else the reduced
    /// heightmap.
    pub fn display_map(&self, id: RasterId) -> Option<&Heightmap> {
        Some(self.layer(id)?.display(&self.map))
    }

    /// The heightmap that the expressions read for a raster layer: the
    /// reduced heightmap of a layer with a face larger than `DISPLAY_CAP`,
    /// or else the whole heightmap. It does not change when the brush
    /// gives back the whole heightmap outside the globe workspace. `None`
    /// while the layer loads.
    pub fn value_map(&self, id: RasterId) -> Option<&Heightmap> {
        if self.loading_raster(id) {
            return None;
        }
        let reduced = self.layer(id).and_then(|layer| layer.reduced.as_ref());
        reduced.or_else(|| self.raster_map(id))
    }

    /// The reduced heightmap of each raster layer that has no whole
    /// heightmap in the main memory.
    pub fn reduced_maps(&self) -> impl Iterator<Item = (RasterId, &Heightmap)> {
        let alone = |layer: &Layer| layer.full.is_none() && Some(layer.id) != self.raster;
        let layers = self.layers.iter().filter(move |layer| alone(layer));
        layers.filter_map(|layer| Some((layer.id, layer.reduced.as_ref()?)))
    }

    /// The bands of a raster layer.
    pub fn bands_mut(&mut self, id: RasterId) -> Option<&mut Bands> {
        if self.raster == Some(id) {
            return Some(&mut self.map.bands);
        }
        let layer = self.layer_mut(id)?;
        let map = layer.full.as_mut().or(layer.reduced.as_mut())?;
        Some(&mut map.bands)
    }

    /// Replaces the reduced heightmap of a raster layer that has no whole
    /// heightmap in the main memory.
    pub fn set_reduced(&mut self, id: RasterId, mut reduced: Heightmap) {
        let budget = self.uploads.budget;
        let Some(layer) = self.layer_mut(id).filter(|layer| layer.reduced.is_some()) else {
            return;
        };
        reduced.set_undo_steps(false);
        layer.edits = detail::next_edits();
        layer.loading = false;
        let changes = Changes {
            reset: true,
            rects: Vec::new(),
        };
        Layer::display_changed(
            &mut layer.copy,
            &mut layer.rivers,
            &reduced,
            &changes,
            budget,
        );
        layer.reduced = Some(reduced);
    }

    /// Puts one tile of the whole heightmap of a raster layer into its
    /// reduced heightmap, after the project file got the tile back. `pixels`
    /// is `None` if the file has no such tile.
    #[tracing::instrument(name = "globe.restore_tile", skip_all)]
    pub fn restore_tile(
        &mut self,
        id: RasterId,
        face: usize,
        column: usize,
        row: usize,
        pixels: Option<&[u16]>,
    ) {
        let budget = self.uploads.budget;
        self.forget_fields();
        if let Some(layer) = self.layer_mut(id).filter(|_| face < FACES) {
            layer.restore_tile(column, row, face, pixels, budget);
        }
    }

    /// The heightmap of each raster layer that has its whole heightmap in
    /// the main memory, for a save.
    pub fn raster_maps(&mut self) -> Vec<(RasterId, &mut Heightmap)> {
        let fitting = self.fitting.as_ref().map(|(id, _)| *id);
        let shown = self.raster.filter(|id| Some(*id) != fitting);
        let shown = shown.map(|id| (id, &mut self.map));
        let layers = self.layers.iter_mut();
        let layers = layers.filter(|layer| !layer.loading);
        let others = layers.filter_map(|layer| Some((layer.id, layer.full.as_mut()?)));
        shown.into_iter().chain(others).collect()
    }

    /// Marks a raster layer as one that loads. Its heightmap holds the
    /// base level until its blocks come with `load_block`.
    pub fn set_loading(&mut self, id: RasterId) {
        if let Some(layer) = self.layer_mut(id) {
            layer.loading = true;
            layer.rivers = None;
        }
    }

    /// True if the globe makes the rivers of a raster layer that the brush
    /// does not paint.
    pub fn has_layer_rivers(&self, id: RasterId) -> bool {
        self.layer(id).is_some_and(|layer| layer.rivers.is_some())
    }

    /// True while a raster layer loads.
    pub fn loading_raster(&self, id: RasterId) -> bool {
        self.layer(id).is_some_and(|layer| layer.loading)
    }

    /// True while a raster layer loads.
    pub fn streaming(&self) -> bool {
        self.layers.iter().any(|layer| layer.loading)
    }

    /// Puts a block from the project file into a raster layer that loads.
    /// Returns false if the layer does not load, for example after its
    /// heightmap was replaced.
    pub fn load_block(&mut self, id: RasterId, block: &LoadBlock) -> bool {
        let budget = self.uploads.budget;
        let face = match block {
            LoadBlock::Tile { face, .. }
            | LoadBlock::Rock { face, .. }
            | LoadBlock::Rect { face, .. } => *face,
        };
        let Some(layer) = self.layer_mut(id).filter(|l| l.loading && face < FACES) else {
            return false;
        };
        layer.load_block(block, budget);
        true
    }

    /// Ends the load of a raster layer. Its rivers start, and the brush can
    /// paint it.
    pub fn end_loading(&mut self, id: RasterId) {
        let Some(layer) = self.layer_mut(id).filter(|layer| layer.loading) else {
            return;
        };
        layer.loading = false;
        layer.edits = detail::next_edits();
        self.forget_fields();
        self.sync_rivers();
        if !self.streaming() {
            self.display_cap = self.first_cap();
            self.sync_copies();
        }
        self.switch_if_idle();
    }

    /// The visible layers of the picture, from the bottom: the heightmap
    /// and the opacity of each raster layer, and each vector layer.
    pub fn picture(&self) -> Vec<PictureLayer<'_>> {
        let Some(stack) = &self.stack else {
            return vec![PictureLayer::Raster(&self.map, 1.0)];
        };
        let layer = |item: &StackItem| match *item {
            StackItem::Raster { id, opacity, .. } => {
                Some(PictureLayer::Raster(self.display_map(id)?, opacity))
            }
            StackItem::Vector(id) => Some(PictureLayer::Vector(id)),
            StackItem::Image { .. } => None,
        };
        stack.iter().filter_map(layer).collect()
    }

    /// Gives its own rivers to each visible height layer that the brush
    /// does not paint, and takes them from each other layer.
    fn sync_rivers(&mut self) {
        let sync = self.rivers.sync();
        let lake_area = self.lake_area();
        for at in 0..self.layers.len() {
            let layer = &self.layers[at];
            let wanted = layer.height
                && !layer.loading
                && self.shows_rivers(layer.id)
                && Some(layer.id) != self.raster;
            let wanted = wanted && self.format.is_some();
            if wanted == layer.rivers.is_some() {
                continue;
            }
            let rivers = wanted.then(|| {
                let mut rivers = Rivers::new(layer.display(&self.map), sync);
                rivers.set_lake_area(lake_area);
                rivers.request();
                LayerRivers {
                    rivers,
                    channels: None,
                    sent: false,
                }
            });
            self.layers[at].rivers = rivers;
        }
    }

    /// Sets the visible layers of the world in draw order, from the bottom.
    /// The globe draws each raster layer of the list with its opacity. A
    /// raster layer that is not in the list holds no memory of the GPU for
    /// the picture.
    pub fn set_stack(&mut self, stack: Vec<StackItem>) {
        let solo = self.stack.is_none();
        let rasters = |stack: &[StackItem]| -> Vec<RasterId> {
            let ids = stack.iter().filter_map(|item| match item {
                StackItem::Raster { id, .. } => Some(*id),
                StackItem::Vector(_) | StackItem::Image { .. } => None,
            });
            let mut ids: Vec<RasterId> = ids.collect();
            ids.sort();
            ids
        };
        let same = self
            .stack
            .as_ref()
            .is_some_and(|old| rasters(old) == rasters(&stack));
        self.stack = Some(stack);
        if solo && self.raster.is_none() {
            // The GPU holds no heightmap that no layer has.
            self.begin_full();
        }
        if !same {
            self.display_cap = self.first_cap();
        }
        self.sync_copies();
        self.sync_images();
        self.sync_rivers();
    }

    /// The visible layers of `set_stack`.
    pub fn stack(&self) -> Option<&[StackItem]> {
        self.stack.as_deref()
    }

    /// Sets the vector layers with a raster mask. The GPU keeps a copy of
    /// each raster layer of a mask, also of a hidden one.
    /// Draws the vector layers `ids` from their tiles, as
    /// `vtiles::VectorTiles` gives them.
    pub fn set_vector_tiles(&mut self, ids: &[LayerId]) {
        if self.vector_tiles != ids {
            self.vector_tiles = ids.to_vec();
        }
    }

    /// True if the brush paints a visible layer with rock layers.
    pub fn has_rock(&self) -> bool {
        let shown = |item: &StackItem| matches!(item, StackItem::Raster { id, .. } if Some(*id) == self.raster);
        let visible = (self.stack.as_ref()).is_none_or(|stack| stack.iter().any(shown));
        visible && self.map.rock().is_some()
    }

    /// True if the brush shows its Rock setting. The uplift and range modes
    /// need a layer with rock layers.
    pub fn has_rock_setting(&self) -> bool {
        self.brush.mode == vale_terrain::Mode::Folds
            || self.brush.strata_shape().is_some() && self.map.rock().is_some()
    }

    /// True if the view shows the rock overlay.
    pub fn rock_overlay(&self) -> bool {
        self.has_rock() && self.preview.rock
    }

    /// Plans the tiles of the vector layers and of the rock overlay under the
    /// view, as `VectorTiles::plan` does, and sends them to the GPU with a
    /// wgpu renderer.
    pub fn plan_vector_tiles(
        &mut self,
        tiles: &mut vtiles::VectorTiles,
        pixels_per_point: f32,
        block: bool,
    ) {
        let grid = self.view_grid(pixels_per_point);
        let link = self.format.map(|_| &self.link);
        let rock = (self.held_rock().or(self.map.rock())).filter(|_| self.rock_overlay());
        let shown = rock.is_some();
        tiles.show_rock(rock);
        self.rock_tiles = shown;
        tiles.plan(&grid, link, block);
    }

    /// Sets the vector layers with a markers mask whose point layer is
    /// visible.
    pub fn set_marker_masks(&mut self, layers: Vec<LayerId>) {
        self.marker_masks = layers;
    }

    pub fn set_raster_masks(&mut self, masks: Vec<(LayerId, RasterMask)>) {
        if masks == self.raster_masks {
            return;
        }
        let rasters = |masks: &[(LayerId, RasterMask)]| {
            let mut ids: Vec<RasterId> = masks.iter().map(|(_, m)| m.raster).collect();
            ids.sort();
            ids.dedup();
            ids
        };
        let same = rasters(&masks) == rasters(&self.raster_masks);
        self.raster_masks = masks;
        if !same {
            self.display_cap = self.first_cap();
            self.sync_copies();
        }
    }

    /// Sets the raster layers of the masks of the map frames. The GPU keeps
    /// a copy of each, also of a hidden one.
    pub fn set_frame_mask_rasters(&mut self, mut rasters: Vec<RasterId>) {
        rasters.sort();
        rasters.dedup();
        if rasters == self.frame_mask_rasters {
            return;
        }
        self.frame_mask_rasters = rasters;
        self.display_cap = self.first_cap();
        self.sync_copies();
    }

    /// Sets the raster layers and the image layers that the map frames
    /// draw. The GPU keeps a copy of each, also of one that the globe does
    /// not draw.
    pub fn set_map_rasters(&mut self, mut rasters: Vec<RasterId>, mut images: Vec<ImageId>) {
        rasters.sort();
        rasters.dedup();
        images.sort();
        images.dedup();
        if (&rasters, &images) == (&self.map_rasters.0, &self.map_rasters.1) {
            return;
        }
        self.map_rasters = (rasters, images);
        self.display_cap = self.first_cap();
        self.sync_copies();
        self.sync_images();
    }

    /// The globe or a map frame draws the raster layer, or a mask reads it.
    pub(super) fn copied(&self, id: RasterId) -> bool {
        self.visible(id)
            || self.raster_masks.iter().any(|(_, m)| m.raster == id)
            || self.frame_mask_rasters.contains(&id)
            || self.map_rasters.0.contains(&id)
    }

    /// The number of the texels of a raster layer, which changes with each
    /// change of a texel.
    pub fn raster_edits(&self, id: RasterId) -> Option<u64> {
        self.layer(id).map(|layer| layer.edits)
    }

    /// True if the list of `set_stack` has the raster layer.
    pub(super) fn visible(&self, id: RasterId) -> bool {
        let stack = self.stack.iter().flatten();
        stack
            .into_iter()
            .any(|item| matches!(item, StackItem::Raster { id: of, .. } if *of == id))
    }

    /// The layer is in the list of visible layers, and its rivers are on.
    pub(super) fn shows_rivers(&self, id: RasterId) -> bool {
        let stack = self.stack.iter().flatten();
        stack
            .into_iter()
            .any(|item| matches!(item, StackItem::Raster { id: of, rivers: true, .. } if *of == id))
    }

    /// The largest face size of a reduced copy by the estimate of the
    /// memory of the visible layers.
    fn first_cap(&self) -> u32 {
        let sizes = self.layers.iter().filter(|layer| self.copied(layer.id));
        let sizes: Vec<(u32, usize)> = sizes
            .map(|layer| layer.display(&self.map))
            .map(|map| (map.face_size() as u32, map.allocated_tiles()))
            .collect();
        reduced_cap(&sizes, self.display_budget)
    }

    /// Gives each visible raster layer a reduced copy with the face size of
    /// the cap, and takes the copy from each other raster layer. One call
    /// starts one new copy in the place of a copy of another size, and the
    /// globe draws the old copy until the new one has each texel.
    fn sync_copies(&mut self) {
        let cap = self.display_cap;
        let budget = self.uploads.budget;
        let mut changed = false;
        let mut replacing = self.layers.iter().any(|layer| layer.old_copy.is_some());
        for at in 0..self.layers.len() {
            let id = self.layers[at].id;
            let map = self.layers[at].display(&self.map);
            // With no renderer, no layer has a copy.
            let size = (self.format.is_some() && self.copied(id))
                .then(|| reduced_face_size(map.face_size() as u32, cap));
            let layer = &self.layers[at];
            let old = layer.copy.as_ref().map(|copy| copy.key.face_size);
            if old == size {
                continue;
            }
            // A loaded copy of another size stays until its new copy is
            // ready. One copy at a time has two sizes.
            let keep = layer
                .copy
                .as_ref()
                .filter(|copy| copy.loaded && size.is_some());
            if keep.is_some() && replacing {
                continue;
            }
            let keep = keep.map(|copy| copy.key);
            replacing |= keep.is_some();
            changed = true;
            self.generations += 1;
            let copy = size.map(|face_size| {
                let mut copy = DisplayCopy {
                    key: MapKey {
                        layer: LayerKey::Raster(id),
                        generation: self.generations,
                        kind: MapKind::Copy,
                        face_size,
                    },
                    uploads: Uploads::default(),
                    loaded: false,
                };
                let fresh = Changes {
                    reset: true,
                    rects: Vec::new(),
                };
                copy.add(map, &fresh, budget);
                copy
            });
            let layer = &mut self.layers[at];
            layer.copy = copy;
            layer.old_copy = keep.filter(|_| layer.copy.is_some());
        }
        if changed {
            self.epoch += 1;
        }
    }

    /// The face size of the reduced copy of a raster layer on the GPU.
    /// `None`: the layer is not visible.
    pub fn display_face_size(&self, id: RasterId) -> Option<u32> {
        let copy = self.layer(id)?.copy.as_ref()?;
        Some(copy.key.face_size)
    }

    /// `true`: each visible raster layer shows on the globe, at full or at
    /// reduced resolution.
    pub fn shown(&self) -> bool {
        let waits = |layer: &Layer| {
            let copy = layer.copy.as_ref();
            copy.is_some_and(|copy| !copy.loaded && layer.old_copy.is_none())
        };
        self.format.is_none() || !self.layers.iter().any(waits)
    }

    /// True while a visible raster layer waits for the texels of its
    /// reduced copy, or a raster layer loads.
    pub fn loading(&self) -> bool {
        let copies = self.layers.iter().filter_map(|layer| layer.copy.as_ref());
        let waits = copies
            .into_iter()
            .any(|copy| !copy.loaded || !copy.uploads.is_empty());
        let wrong = |layer: &Layer| {
            let size = reduced_face_size(
                layer.display(&self.map).face_size() as u32,
                self.display_cap,
            );
            layer
                .copy
                .as_ref()
                .is_some_and(|copy| copy.key.face_size != size)
        };
        let images = self.images_loading();
        let copies = waits || images || self.layers.iter().any(wrong);
        (self.format.is_some() && copies) || self.streaming()
    }

    /// The memory of the channel maps of the rivers of the layers on the GPU
    /// after the last frame, in bytes. The budget of the reduced copies
    /// does not count it.
    pub fn river_bytes(&self) -> u64 {
        self.link.copy_bytes().2
    }

    /// The memory of the heightmaps of the raster layers in the main
    /// memory, in bytes: the whole heightmaps and the reduced heightmaps.
    pub fn map_bytes(&self, id: RasterId) -> usize {
        let Some(layer) = self.layer(id) else {
            return 0;
        };
        let brush = (self.raster == Some(id)).then_some(&self.map);
        let maps = [brush, layer.full.as_ref(), layer.reduced.as_ref()];
        maps.into_iter()
            .flatten()
            .map(Heightmap::memory_bytes)
            .sum()
    }

    /// True while texels wait for the full heightmap on the GPU. With no
    /// renderer, no texel waits.
    pub(super) fn uploading(&self) -> bool {
        self.format.is_some() && self.full.is_some() && !self.uploads.is_empty()
    }

    /// The memory of the reduced copies on the GPU after the last frame, in
    /// bytes.
    pub fn display_bytes(&self) -> u64 {
        self.link.copy_bytes().1
    }

    /// True if the globe draws the raster layer from the full heightmap that
    /// the brush paints, and not from its reduced copy.
    pub fn draws_full(&self, id: RasterId) -> bool {
        self.raster == Some(id) && self.full.is_some() && self.full_loaded
    }

    /// Makes each reduced copy and each copy of an image smaller if the
    /// copies hold more memory than the budget.
    pub(super) fn check_budget(&mut self) {
        let (epoch, bytes, _) = self.link.copy_bytes();
        let bytes = bytes + self.image_bytes();
        let over = epoch == self.epoch && bytes > self.display_budget && !self.loading();
        if over && self.display_cap > DISPLAY_CAP_MIN {
            self.display_cap /= 2;
        }
        self.sync_copies();
        self.sync_images();
    }

    /// The key of the full heightmap on the GPU for the changes in the
    /// queue of the GPU.
    pub(super) fn tag(&self) -> MapKey {
        self.full.unwrap_or(NO_MAP)
    }

    /// Replaces the heightmap that the brush paints. The raster layer of
    /// the heightmap stays. A stroke or an import that runs ends with no
    /// result.
    pub fn set_map(&mut self, map: Heightmap) {
        self.map = map;
        self.reset_map();
    }

    /// Makes the state of the globe that of a heightmap that it did not
    /// hold before. The GPU gets each texel again.
    fn reset_map(&mut self) {
        self.map.mark_reset();
        self.import = None;
        self.import_result = None;
        self.fitting = None;
        self.fit_uniform = None;
        self.reset_state();
        self.begin_full();
    }

    /// Makes the state of the brush and of the rivers that of a new
    /// heightmap in `map`.
    fn reset_state(&mut self) {
        self.map.set_undo_steps(self.memory_undo);
        self.rivers = Rivers::new(&self.map, self.rivers.sync());
        self.eroder.cancel();
        self.eroder.set_rock(None);
        self.basiner.cancel();
        self.islander.cancel();
        self.mountaineer.cancel();
        self.folder.cancel();
        self.channels = None;
        self.channels_sent = false;
        self.chosen = None;
        self.window = None;
        self.stats.face_size = self.map.face_size() as u32;
        self.inputs.clear();
        self.backlog.clear();
        self.stroke = None;
        if let Some(test) = self.test.take() {
            self.brush = test.saved;
        }
        self.follow_range();
    }

    /// Gives the brush the range of `map`.
    fn follow_range(&mut self) {
        self.range = self.map.elevation();
        let range = (self.range.min, self.range.max);
        self.brush.set_layer(range, self.height);
    }

    /// Makes the brush, the rivers, and the jobs follow a new range of
    /// `map`, as a change of the layer does. The levels of the sea and of
    /// the rivers move with the range.
    pub(super) fn range_changed(&mut self) {
        self.eroder.cancel();
        self.eroder.set_rock(None);
        self.basiner.cancel();
        self.islander.cancel();
        self.mountaineer.cancel();
        self.folder.cancel();
        self.channels = None;
        self.channels_sent = false;
        self.window = None;
        self.rivers = Rivers::new(&self.map, self.rivers.sync());
        self.follow_range();
        if self.format.is_some() {
            self.request_rivers();
        }
    }

    /// Starts a new full heightmap on the GPU for `map`. The GPU gets each
    /// texel. The GPU holds a full heightmap only for a raster layer, or for
    /// a globe that draws `map` as one layer.
    pub(super) fn begin_full(&mut self) {
        self.generations += 1;
        let layer = match (self.raster, &self.stack) {
            (Some(id), _) => Some(LayerKey::Raster(id)),
            (None, None) => Some(LayerKey::Solo),
            (None, Some(_)) => None,
        };
        self.full = layer.map(|layer| MapKey {
            layer,
            generation: self.generations,
            kind: MapKind::Full,
            face_size: self.map.face_size() as u32,
        });
        self.full_loaded = false;
        self.uploads.restart();
        let budget = self.uploads.budget;
        for (face, rect) in self.map.allocated_rects() {
            self.uploads.add(face, rect, 1, budget, false);
        }
    }

    /// Sets the largest face that the device can show, as `attach` does.
    #[doc(hidden)]
    pub fn limit_face_size(&mut self, limit: usize) {
        self.max_face_size = limit;
    }

    /// Connects the globe to the renderer of the UI. A face is not larger
    /// than the largest texture of the device.
    pub fn attach(&mut self, render_state: &egui_wgpu::RenderState) {
        self.attach_view(render_state, self.world_view == WorldView::Flat);
    }

    /// Does the work of `attach`. The shaders of the flat view (`flat`) or
    /// of the globe compile first.
    pub fn attach_view(&mut self, render_state: &egui_wgpu::RenderState, flat: bool) {
        self.format = Some(render_state.target_format);
        gpu::start(render_state, &self.link, flat);
        self.eroder.particle_gpu.attach(render_state);
        let info = render_state.adapter.get_info();
        self.stats.adapter = format!("{} ({:?})", info.name, info.backend);
        let limit = render_state.device.limits().max_texture_dimension_2d as usize;
        self.max_face_size = limit;
        if self.map.face_size() > limit {
            let id = self.raster.take();
            self.layers.retain(|layer| Some(layer.id) != id);
            self.height = true;
            self.pending = None;
            self.set_face_size(self.new_face_size.min(limit));
        }
        self.layers.retain(|layer| layer.face_size <= limit);
        self.new_face_size = self.new_face_size.min(limit);
        // The renderer has no texel and no river of a layer.
        self.sync_maps();
        for layer in &mut self.layers {
            (layer.copy, layer.old_copy, layer.rivers) = (None, None, None);
        }
        self.details.clear();
        self.sync_copies();
        self.reset_images();
        self.sync_rivers();
        self.reset_state();
        self.begin_full();
        self.request_rivers();
    }

    /// The format of the glass of the cards. `None`: a card has a plain
    /// fill.
    pub fn backdrop(&self) -> Option<wgpu::TextureFormat> {
        self.format.filter(|_| self.glass)
    }

    /// The smoothing of a raster layer in the list of layers. A layer that
    /// is not in the list has the default smoothing.
    fn smoothing(&self, id: RasterId) -> Smoothing {
        let stack = self.stack.as_deref().unwrap_or_default();
        let found = stack.iter().find_map(|item| match *item {
            StackItem::Raster {
                id: of, smoothing, ..
            } if of == id => Some(smoothing),
            _ => None,
        });
        found.unwrap_or_default()
    }

    /// The display of a raster layer in the list of layers. A layer that is
    /// not in the list has the display of the preview.
    fn display_of(&self, id: RasterId) -> RasterDisplay {
        let stack = self.stack.as_deref().unwrap_or_default();
        let found = stack.iter().find_map(|item| match *item {
            StackItem::Raster {
                id: of, display, ..
            } if of == id => Some(display),
            _ => None,
        });
        found.unwrap_or(self.preview.display)
    }

    /// The levels of the smooth field for a source of `face_size` texels
    /// with `bands` at the zoom of the view.
    pub(super) fn lod_of(&self, smoothing: Smoothing, bands: &Bands, face_size: u32) -> Lod {
        let sea = sea_of(bands, smoothing);
        Lod::of(smoothing, sea, self.radius(), face_size)
    }

    /// The levels of the smooth field that the globe shows for a raster
    /// layer at the zoom of the view. A layer that the globe does not draw
    /// has the full detail.
    fn shown_lod(&self, id: RasterId) -> Lod {
        let Some((key, map)) = self.source(id).zip(self.display_map(id)) else {
            return Lod::FULL;
        };
        self.lod_of(self.smoothing(id), &map.bands, key.face_size)
    }

    /// The level of the smooth field that the globe shows above sea level
    /// for a raster layer at the zoom of the view. 0 is the full detail, and
    /// so is a layer that the globe does not draw.
    pub fn smoothing_level(&self, id: RasterId) -> f64 {
        self.shown_lod(id).land
    }

    /// The level of the smooth field that the globe shows far below sea
    /// level for a raster layer, as `smoothing_level`. A layer with no sea
    /// level has the level of `smoothing_level`.
    pub fn sea_smoothing_level(&self, id: RasterId) -> f64 {
        self.shown_lod(id).sea_lod
    }

    /// The value that the globe shows for a raster layer at a direction,
    /// from 0 to 1 as a level of the heightmap over 65,535. It is the field
    /// of `smoothing_level`, with the blend to the field of
    /// `sea_smoothing_level` below sea level, from the same heightmap as the
    /// GPU. Where a texel of a level is smaller than a pixel, the field is
    /// at the level of `pixel_level`. `None`: the globe does not draw the
    /// layer.
    pub fn shown_field(&self, id: RasterId, dir: V3) -> Option<f64> {
        let key = self.source(id)?;
        let map = match self.draws_full(id) {
            true => &self.map,
            false => self.display_map(id)?,
        };
        let mut lod = self.lod_of(self.smoothing(id), &map.bands, key.face_size);
        let fine = self.pixel_level(dir, key.face_size);
        lod.land = lod.land.max(fine);
        lod.sea_lod = lod.sea_lod.max(fine);
        let mut fields = self.fields.lock().expect("no panic holds the lock");
        let found = fields
            .iter()
            .find(|(of, _)| *of == key)
            .map(|(_, p)| p.clone());
        let pyramid = found.unwrap_or_else(|| {
            let pyramid = Arc::new(copy_pyramid(map, key.face_size));
            fields.retain(|(of, _)| of.layer != key.layer);
            fields.push((key, pyramid.clone()));
            pyramid
        });
        let stops = edge_stops(&map.bands, self.display_of(id));
        let (lods, sea) = ([lod.land, lod.sea_lod], [lod.sea, lod.depth]);
        let shown = pyramid.shown_slope(dir, lods, sea, lod.edges(&stops));
        Some(shown[0])
    }

    /// The level of a source of `face_size` texels where one texel at `dir`
    /// covers half a pixel to one pixel of the last frame, as the GPU finds it. On
    /// the flat map, a pixel covers its size at the true scale.
    pub fn pixel_level(&self, dir: V3, face_size: u32) -> f64 {
        let ppp = self
            .view_grid
            .as_ref()
            .map_or(1.0, |(place, _)| f64::from(place.pixels_per_point));
        let mut pixel = 1.0 / (self.radius() * ppp);
        if self.world_view == WorldView::Globe {
            pixel /= self.view.rot.mul_vec(dir)[2].max(0.05);
        }
        (pixel * f64::from(face_size) / FRAC_PI_2).log2().floor()
    }

    pub(super) fn forget_fields(&mut self) {
        self.stops.clear();
        self.join_targets();
        self.fields
            .get_mut()
            .expect("no panic holds the lock")
            .clear();
    }
}
