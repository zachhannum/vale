//! The GPU frames, the captures, and the detail tiles of the globe.

use std::sync::{Arc, mpsc};
use std::time::Instant;

use eframe::egui::Vec2;
use eframe::egui_wgpu::wgpu;
use vale_globe::detail::DetailRequest;
use vale_globe::frame::{FrameDraw, FrameItem, FramePlace};
use vale_globe::gpu::{
    Capture, Captured, Draw, Frame, GlobeCallback, Group, Job as GpuJob, LayerKey, MapKey, MapKind,
    Pass, TileLayer,
};
use vale_globe::{detail, flat};
use vale_store::{BlendMode, Hillshade, RasterDisplay, RasterId};
use vale_terrain::reduced_face_size;

use super::draw::{RasterMask, StackItem};
use super::layer::Layer;
use super::paint::{
    CAPTURE_TARGET, FRAME_TARGET, FrameLayer, ImageDraw, LayerDraw, MASK_CAPTURE_TARGET,
    mask_range, memory_map, point_scale, run_target,
};
use super::stops::{Lod, sea_of};
use super::{Canvas, DETAIL_TIME, Globe, ViewPlace};

impl Globe {
    /// The heightmaps on the GPU for the callbacks of one frame of the UI.
    pub(super) fn gpu_frame(
        &self,
        format: wgpu::TextureFormat,
        smooth_full: bool,
        river_layers: &[(LayerKey, usize)],
        flat: Option<Arc<flat::FlatMesh>>,
    ) -> Arc<Frame> {
        Arc::new(Frame {
            format,
            link: self.link.clone(),
            full: self.full,
            smooth_full,
            copies: {
                let layers = self.layers.iter();
                let keys = |l: &Layer| [l.copy.as_ref().map(|copy| copy.key), l.old_copy];
                layers.flat_map(keys).flatten().collect()
            },
            details: self.details.keys(),
            rivers: river_layers.iter().map(|(layer, _)| *layer).collect(),
            images: self.image_keys(),
            tile_layers: {
                let vector = self.vector_tiles.iter().copied().map(TileLayer::Vector);
                let rock = self.rock_tiles.then_some(TileLayer::Rock);
                vector.chain(rock).collect()
            },
            extent: self.extent.clone(),
            flat,
            epoch: self.epoch,
            line_layers: Vec::new(),
        })
    }

    /// The passes of the layers that a map frame shows, one list for each
    /// run of `FrameDraw::runs`, and `true` if one reads the full heightmap.
    /// The layers below the top raster layer that hides them do not show,
    /// in its run and in the runs below it. A layer that the GPU does not
    /// have does not show.
    fn frame_passes(
        &self,
        canvas: Canvas,
        frame: &FrameDraw,
        clip: [f32; 4],
    ) -> (Vec<Vec<Draw>>, bool) {
        let mut smooth_full = false;
        let mut runs: Vec<Vec<FrameLayer>> = Vec::new();
        for run in frame.runs() {
            let mut shown = Vec::new();
            for item in run {
                match item {
                    FrameItem::Raster(id, look) => {
                        let source = self.source(*id).zip(self.display_map(*id));
                        let Some((key, map)) = source else { continue };
                        smooth_full |= Some(key) == self.full;
                        let layer = LayerDraw {
                            key: self.details.source(frame.id, *id).unwrap_or(key),
                            bands: look.bands.as_ref().unwrap_or(&map.bands),
                            opacity: look.look.opacity.clamp(0.0, 1.0),
                            display: look.look.display,
                            smoothing: look.smoothing,
                            hillshade: look.hillshade,
                            rivers: None,
                            window: false,
                            lines: look.lines,
                            blend: look.look.blend,
                            fit: self.fit_of(key),
                        };
                        shown.push(FrameLayer::Raster(layer));
                    }
                    FrameItem::Image(id, look) => {
                        if let Some(key) = self.image_source(*id) {
                            shown.push(FrameLayer::Image(ImageDraw {
                                key,
                                opacity: look.opacity.clamp(0.0, 1.0),
                                blend: look.blend,
                            }));
                        }
                    }
                    FrameItem::Cut => {}
                }
            }
            runs.push(shown);
        }
        let hides = |layer: &FrameLayer| matches!(layer, FrameLayer::Raster(l) if l.opacity >= 1.0 && l.blend == BlendMode::Normal);
        let top = (runs.iter().enumerate().rev())
            .find_map(|(k, run)| Some((k, run.iter().rposition(hides)?)));
        if let Some((k, start)) = top {
            runs[..k].iter_mut().for_each(Vec::clear);
            runs[k].drain(..start);
        }
        let place = Some(&frame.place);
        let pass = |layer: &FrameLayer| match layer {
            FrameLayer::Raster(layer) => Draw {
                pass: Pass::Layer(layer.key.layer),
                source: Some(layer.key),
                image: None,
                rivers: false,
                lines: layer.lines
                    && layer.fit.is_none()
                    && layer.display == RasterDisplay::Bands
                    && layer.bands.stops().iter().any(|stop| stop.line.on),
                clip,
                uniforms: self.uniforms(canvas, Some(layer), false, place),
            },
            FrameLayer::Image(image) => self.image_pass(canvas, image, clip, place),
        };
        let passes = runs.iter().map(|run| run.iter().map(pass).collect());
        (passes.collect(), smooth_full)
    }

    /// The pass of an image layer.
    pub(super) fn image_pass(
        &self,
        canvas: Canvas,
        image: &ImageDraw,
        clip: [f32; 4],
        frame: Option<&FramePlace>,
    ) -> Draw {
        let mut uniforms = self.uniforms(canvas, None, false, frame);
        let key = image.key;
        uniforms.params = [key.width as f32, key.mips as f32, 0.0, 0.0];
        uniforms.layer[0] = image.opacity;
        uniforms.turn[2] = image.blend.index() as f32;
        Draw {
            pass: Pass::Image(key.image),
            source: None,
            image: Some(key),
            rivers: false,
            lines: false,
            clip,
            uniforms,
        }
    }

    /// The callbacks that draw the raster layers and the image layers in the
    /// map frames of a page, for each frame one for each run of
    /// `FrameDraw::runs`, or `None` with no wgpu renderer. A run with nothing
    /// to draw has no callback. A run draws its layers in the flat map of the
    /// projection of its frame, in a target of its own. It draws no rivers.
    /// `pixel_grid` is the `Group::pixel_grid` of each frame.
    pub fn paint_frames(
        &mut self,
        canvas: Canvas,
        frames: Vec<FrameDraw>,
        pixel_grid: [f32; 3],
    ) -> Option<Vec<(u32, Vec<Option<GlobeCallback>>)>> {
        let format = self.format?;
        self.queue_changes();
        let river_layers = self.send_rivers();
        let mut smooth_full = false;
        let mut draws = Vec::new();
        for frame in frames {
            let [x, y, w, h] = frame.rect;
            let clip = [0.0, 0.0, w as f32, h as f32];
            let (runs, full) = self.frame_passes(canvas, &frame, clip);
            smooth_full |= full;
            let groups = (runs.into_iter().enumerate()).map(|(k, passes)| {
                (!passes.is_empty()).then(|| Group {
                    target: run_target(FRAME_TARGET, frame.id, k),
                    place: Some([x, y, w, h]),
                    mesh: Some(frame.mesh.clone()),
                    mask: frame.mask.clone(),
                    draws: passes,
                    capture: None,
                    vector: None,
                    cover: None,
                    cover_offset: 0.0,
                    holes: None,
                    pixel_grid,
                    opacity: 1.0,
                    cache: false,
                })
            });
            draws.push((frame.id, groups.collect::<Vec<_>>()));
        }
        let gpu = self.gpu_frame(format, smooth_full, &river_layers, None);
        let callback = |group: Group| GlobeCallback {
            frame: gpu.clone(),
            job: GpuJob::Group(Box::new(group)),
        };
        let frames = draws.into_iter().map(|(id, groups)| {
            let callbacks = groups.into_iter().map(|g| g.map(callback));
            (id, callbacks.collect())
        });
        Some(frames.collect())
    }

    /// Makes the callbacks that draw and return the raster layers and the
    /// image layers of one map frame, one for each run of
    /// `FrameDraw::runs`. A run with nothing to draw has no callback. The
    /// callbacks do not paint on the screen. `None` with no wgpu renderer.
    #[allow(clippy::type_complexity)]
    pub fn capture_frame(
        &mut self,
        canvas: Canvas,
        frame: FrameDraw,
    ) -> Option<Vec<Option<(GlobeCallback, mpsc::Receiver<Result<Captured, String>>)>>> {
        let format = self.format?;
        self.queue_changes();
        let river_layers = self.send_rivers();
        let clip = [0.0, 0.0, frame.rect[2] as f32, frame.rect[3] as f32];
        let (runs, smooth_full) = self.frame_passes(canvas, &frame, clip);
        let gpu = self.gpu_frame(format, smooth_full, &river_layers, None);
        let captures = (runs.into_iter().enumerate()).map(|(k, draws)| {
            if draws.is_empty() {
                return None;
            }
            let (capture, receiver) = Capture::new();
            let group = Group {
                target: run_target(CAPTURE_TARGET, frame.id, k),
                place: Some([0, 0, frame.rect[2], frame.rect[3]]),
                mesh: Some(frame.mesh.clone()),
                mask: frame.mask.clone(),
                draws,
                capture: Some(capture),
                vector: None,
                cover: None,
                cover_offset: 0.0,
                holes: None,
                pixel_grid: [0.0; 3],
                opacity: 1.0,
                cache: false,
            };
            let callback = GlobeCallback {
                frame: gpu.clone(),
                job: GpuJob::Group(Box::new(group)),
            };
            Some((callback, receiver))
        });
        Some(captures.collect())
    }

    /// True if the GPU has all that the mask of `mask` in a map frame
    /// needs: the texels of its raster layer, and the detail maps of the
    /// frame if the frame shows the layer.
    pub fn mask_ready(&self, frame: &FrameDraw, mask: &RasterMask) -> bool {
        let id = mask.raster;
        if self.loading_raster(id) {
            return false;
        }
        let copy = self.layer(id).and_then(|layer| layer.copy.as_ref());
        let texels = match self.draws_full(id) {
            true => !self.uploading(),
            false => copy.is_some_and(|copy| copy.loaded),
        };
        let details = frame.raster_look(id).is_none() || self.details.ready(frame.id);
        self.format.is_some() && texels && details
    }

    /// Makes a callback that draws and returns the cover of the raster mask
    /// `mask` in a map frame: for each pixel of the frame, the part inside
    /// the value range, from 0 to 255, at the band edges that the frame
    /// draws. The mask reads the raster layer with its look in the map of
    /// the frame. A frame draws no lakes. Masks of one frame need different
    /// numbers `index`. The callback does not paint on the screen. `None`
    /// with no wgpu renderer, or while the GPU does not have the raster
    /// layer.
    pub fn capture_frame_mask(
        &mut self,
        canvas: Canvas,
        frame: &FrameDraw,
        mask: &RasterMask,
        index: u16,
    ) -> Option<(GlobeCallback, mpsc::Receiver<Result<Captured, String>>)> {
        let format = self.format?;
        self.queue_changes();
        let river_layers = self.send_rivers();
        let id = mask.raster;
        let (key, map) = self.source(id).zip(self.display_map(id))?;
        // A raster layer that the frame does not draw has no lines.
        let (display, smoothing, lines, bands) = match frame.raster_look(id) {
            Some(look) => (look.look.display, look.smoothing, look.lines, &look.bands),
            None => {
                let hidden = frame.mask_looks.iter().find(|(r, _)| *r == id);
                match hidden {
                    Some((_, look)) => (RasterDisplay::Bands, look.smoothing, false, &look.bands),
                    None => (RasterDisplay::Bands, mask.smoothing, false, &None),
                }
            }
        };
        let bands = bands.as_ref().unwrap_or(&map.bands);
        let key = self.details.source(frame.id, id).unwrap_or(key);
        let smooth_full = Some(key) == self.full;
        let layer = LayerDraw {
            key,
            bands,
            opacity: 1.0,
            display,
            smoothing,
            hillshade: Hillshade::default(),
            rivers: None,
            window: false,
            lines,
            blend: BlendMode::Normal,
            fit: self.fit_of(key),
        };
        let [.., w, h] = frame.rect;
        let mut uniforms = self.uniforms(canvas, Some(&layer), false, Some(&frame.place));
        uniforms.range = mask_range(bands, mask);
        let cover = Draw {
            pass: Pass::Layer(key.layer),
            source: Some(key),
            image: None,
            rivers: false,
            lines: lines
                && display == RasterDisplay::Bands
                && bands.stops().iter().any(|stop| stop.line.on),
            clip: [0.0, 0.0, w as f32, h as f32],
            uniforms,
        };
        let (capture, receiver) = Capture::new();
        let group = Group {
            target: MASK_CAPTURE_TARGET + (u64::from(index) << 32) + u64::from(frame.id),
            place: Some([0, 0, w, h]),
            mesh: Some(frame.mesh.clone()),
            mask: None,
            draws: Vec::new(),
            capture: Some(capture),
            vector: None,
            cover: Some(cover),
            cover_offset: mask.offset * point_scale(canvas.pixels_per_point, Some(&frame.place)),
            holes: None,
            pixel_grid: [0.0; 3],
            opacity: 1.0,
            cache: false,
        };
        let gpu = self.gpu_frame(format, smooth_full, &river_layers, None);
        let callback = GlobeCallback {
            frame: gpu,
            job: GpuJob::Group(Box::new(group)),
        };
        Some((callback, receiver))
    }

    /// Tells the globe the map frames that draw in this frame of the UI, so
    /// that each frame gets the detail of its raster layers. Call it one
    /// time in each frame of the UI that draws frames, before
    /// `paint_frames`, with each frame that draws, the frames of an export
    /// too. Each frame needs its own `id`.
    ///
    /// A frame that needs finer texels than the copy of a raster layer has
    /// gets the tiles of a detail map under it. The tiles of a layer that
    /// has its whole heightmap in the main memory arrive in this call, for
    /// a limited time in each call. The tiles of a layer whose tiles are in
    /// the project file come from `detail_requests` and
    /// `give_detail_tile`. With no renderer, the globe finds what the
    /// frames need, and a tile from the main memory arrives with no texels.
    pub fn want_frames(&mut self, frames: &[FrameDraw]) {
        let mut shown = Vec::new();
        for frame in frames {
            for (id, look) in frame.rasters() {
                let Some(layer) = self.layer(id).filter(|_| self.copied(id)) else {
                    continue;
                };
                let full_face = layer.face_size as u32;
                let map = layer.display(&self.map);
                let bands = look.bands.as_ref().unwrap_or(&map.bands);
                let sea = sea_of(bands, look.smoothing);
                let ppr = frame.place.points_per_radian;
                // The tiles are for the finer of the two levels, and their
                // levels reach the coarser one.
                let lod = Lod::of(look.smoothing, sea, ppr, full_face);
                shown.push(detail::Shown {
                    frame: frame.id,
                    raster: id,
                    full_face,
                    copy_face: self.copy_face(id),
                    base: layer.display(&self.map).base(),
                    edits: layer.edits,
                    lod: lod.finest(),
                    coarse: lod.coarsest(),
                });
            }
        }
        let link = self.format.map(|_| &self.link);
        self.details
            .want_frames(frames, &shown, link, &mut self.generations);
        self.load_memory_tiles();
    }

    /// Finds the tiles of the detail maps that the view needs, as
    /// `want_frames` does for the map frames: for each raster layer that
    /// the view draws, under the part of the world that shows, at the level
    /// with one texel or more in each pixel of the screen.
    pub fn want_view(&mut self, pixels_per_point: f32) {
        let Some(stack) = self.stack.as_deref() else {
            return;
        };
        // The view draws from the top raster layer that hides each layer
        // below it, as `paint` does.
        let opaque = |item: &StackItem| match *item {
            StackItem::Raster {
                id, opacity, blend, ..
            } => {
                let drawn = self.layer(id).is_some() && self.visible(id);
                drawn && opacity >= 1.0 && blend == BlendMode::Normal
            }
            _ => false,
        };
        let start = stack.iter().rposition(opaque).unwrap_or(0);
        let mut shown = Vec::new();
        for item in &stack[start..] {
            let StackItem::Raster { id, smoothing, .. } = *item else {
                continue;
            };
            let Some(layer) = self.layer(id).filter(|_| self.visible(id)) else {
                continue;
            };
            let full_face = layer.face_size as u32;
            let bands = &layer.display(&self.map).bands;
            let lod = self.lod_of(smoothing, bands, full_face);
            shown.push(detail::Shown {
                frame: detail::VIEW,
                raster: id,
                full_face,
                copy_face: self.copy_face(id),
                base: layer.display(&self.map).base(),
                edits: layer.edits,
                lod: lod.finest(),
                coarse: lod.coarsest(),
            });
        }
        let grid = self.view_grid(pixels_per_point);
        let link = self.format.map(|_| &self.link);
        self.details
            .want_view(grid, &shown, link, &mut self.generations);
        self.load_memory_tiles();
    }

    /// The grid of the view, from the last call if the view did not move.
    pub(super) fn view_grid(&mut self, pixels_per_point: f32) -> Arc<detail::Grid> {
        let place = ViewPlace {
            world_view: self.world_view,
            globe: self.view,
            flat_center: self.flat.center,
            flat_zoom: self.flat.zoom,
            spec: self.flat.mesh().spec,
            rect: self.rect,
            pixels_per_point,
        };
        if let Some((_, grid)) = self.view_grid.as_ref().filter(|(p, _)| *p == place) {
            return grid.clone();
        }
        let size = self.rect.size() * pixels_per_point;
        let size = [size.x.max(1.0) as u32, size.y.max(1.0) as u32];
        let min = self.rect.min;
        let grid = Arc::new(detail::Grid::from_fn(size, |x, y| {
            let at = Vec2::new(x as f32, y as f32) / pixels_per_point;
            self.unproject(min + at)
        }));
        self.view_grid = Some((place, grid.clone()));
        grid
    }

    /// Gives the detail maps the tiles that they need from the main memory,
    /// for a limited time.
    #[tracing::instrument(name = "globe.load_memory_tiles", skip_all)]
    fn load_memory_tiles(&mut self) {
        let link = self.format.map(|_| &self.link);
        let start = Instant::now();
        let gpu = self.format.is_some();
        for req in self.details.missing() {
            if start.elapsed() > DETAIL_TIME {
                break;
            }
            let Some(map) = memory_map(&self.layers, &self.map, self.raster, req.raster) else {
                continue;
            };
            let data = gpu.then(|| detail::detail_tile(map, &req));
            self.details.store(&req, data, link);
        }
    }

    /// True while a map frame waits for tiles of a detail map: from the
    /// main memory, or from the project file.
    pub fn details_loading(&self) -> bool {
        self.details.loading()
            && (self.details.in_flight() > 0 || !self.details.missing().is_empty())
    }

    /// The heightmap on the GPU that the view draws a raster layer from: a
    /// detail map when the view needs finer texels than `source` has and
    /// the detail map is ready, or else `source`.
    pub(super) fn view_source(&self, id: RasterId) -> Option<MapKey> {
        self.details.source(detail::VIEW, id).or(self.source(id))
    }

    /// The level of the whole heightmap that the view reads a raster layer
    /// at, by the last `want_view`. `None`: the view reads `source`.
    pub fn view_detail_level(&self, id: RasterId) -> Option<u32> {
        self.details.level(detail::VIEW, id)
    }

    /// True if the GPU has each tile of the detail maps that the view of
    /// the last `want_view` needs.
    pub fn view_details_ready(&self) -> bool {
        self.details.ready(detail::VIEW)
    }

    /// True if the view of the last `want_view` reads each raster layer at
    /// the level that its pixels need.
    pub fn view_fits(&self) -> bool {
        self.details.fits(detail::VIEW)
    }

    /// The face size of the copy that a frame reads a raster layer from
    /// when it has no detail map.
    fn copy_face(&self, id: RasterId) -> u32 {
        if let Some(key) = self.source(id) {
            return key.face_size;
        }
        let map = self.layer(id).map(|layer| layer.display(&self.map));
        map.map_or(1, |map| {
            reduced_face_size(map.face_size() as u32, self.display_cap)
        })
    }

    /// New tiles of detail maps that the project file must give, for the
    /// raster layers that do not have their whole heightmap in the main
    /// memory. Each one then waits for `give_detail_tile`. At most
    /// `DETAIL_IN_FLIGHT` wait at one time.
    pub fn detail_requests(&mut self) -> Vec<DetailRequest> {
        let room = detail::DETAIL_IN_FLIGHT.saturating_sub(self.details.in_flight());
        let from_file = |req: &DetailRequest| {
            memory_map(&self.layers, &self.map, self.raster, req.raster).is_none()
        };
        let missing = self.details.missing().into_iter().filter(from_file);
        let reqs: Vec<DetailRequest> = missing.take(room).collect();
        self.details.start(&reqs);
        reqs
    }

    /// True if a request of `detail_requests` still waits, so a frame
    /// needs its tile. The project file can skip a request that no frame
    /// needs.
    pub fn wants_detail(&self, req: &DetailRequest) -> bool {
        self.details.wants(req)
    }

    /// Gives the texels of the tile of a request of `detail_requests`:
    /// level 0 of the tile, row by row, and the block of each higher level
    /// under it, as `detail::detail_tile` makes them. `None`: each texel of the tile
    /// has the base level. The globe drops a tile that no frame needs any
    /// more.
    pub fn give_detail_tile(&mut self, req: DetailRequest, data: Option<Vec<Vec<u16>>>) {
        if !self.details.finish(&req) {
            return;
        }
        let link = self.format.map(|_| &self.link);
        self.details.store(&req, data, link);
    }

    /// True if the GPU has all that a map frame needs: the copy of each
    /// raster layer and each image layer that it shows, and each tile of
    /// its detail maps. A frame that the last `want_frames` did not have
    /// is not ready.
    pub fn frame_ready(&self, frame: &FrameDraw) -> bool {
        let mut rasters = frame.rasters().filter(|(id, _)| self.copied(*id));
        let copies = rasters.all(|(id, _)| {
            let copy = self.layer(id).and_then(|layer| layer.copy.as_ref());
            let drawn = self.draws_full(id) || copy.is_some_and(|copy| copy.loaded);
            drawn && !self.loading_raster(id)
        });
        let mut images = frame.images().filter(|id| self.image_visible(*id));
        let images = images.all(|id| self.image_source(id).is_some());
        let copies = self.format.is_none() || (copies && images);
        copies && self.details.ready(frame.id)
    }

    /// True if a map frame of the last `want_frames` reads each raster
    /// layer at the level that its pixels need. With a need over the
    /// memory of the detail maps, a frame reads a coarser level.
    pub fn frame_fits(&self, frame: u32) -> bool {
        self.details.fits(frame)
    }

    /// The level of the whole heightmap that a map frame reads a raster
    /// layer at, by the last `want_frames`. `None`: the frame reads the
    /// copy.
    pub fn frame_detail_level(&self, frame: u32, id: RasterId) -> Option<u32> {
        self.details.level(frame, id)
    }

    /// True if the GPU has each tile of the detail maps that a map frame of
    /// the last `want_frames` needs.
    pub fn frame_details_ready(&self, frame: u32) -> bool {
        self.details.ready(frame)
    }

    /// The tiles of the detail map that a map frame needs for a raster
    /// layer, by the last `want_frames`: the face, the column, and the row
    /// of each.
    pub fn frame_detail_tiles(&self, frame: u32, id: RasterId) -> Vec<detail::TileKey> {
        self.details.tiles(frame, id)
    }

    /// The memory of the detail maps on the GPU, in bytes, by the estimate
    /// of the globe.
    pub fn detail_bytes(&self) -> u64 {
        self.details.bytes()
    }

    /// Sets the memory of the GPU for the detail maps, in bytes. `None`:
    /// `detail::DETAIL_BUDGET`.
    pub fn set_detail_budget(&mut self, budget: Option<u64>) {
        self.details.budget = budget;
    }

    /// The layer of a raster mask, as the canvas draws its raster layer: with
    /// the look of the raster layer in the list `stack`, or with no lines
    /// and no rivers for a hidden raster layer. `None` while the GPU does
    /// not have the raster layer.
    pub(super) fn mask_draw(
        &self,
        stack: &[StackItem],
        mask: &RasterMask,
        rivers: &impl Fn(LayerKey, RasterDisplay, bool) -> Option<usize>,
    ) -> Option<(LayerDraw<'_>, RasterMask)> {
        let (key, map) = self
            .source(mask.raster)
            .zip(self.display_map(mask.raster))?;
        let shown = stack.iter().find_map(|item| match *item {
            StackItem::Raster {
                id,
                display,
                smoothing,
                rivers,
                lines,
                ..
            } if id == mask.raster => Some((display, smoothing, rivers, lines)),
            _ => None,
        });
        let (display, smoothing, on, lines) =
            shown.unwrap_or((RasterDisplay::Bands, mask.smoothing, false, false));
        let draw = LayerDraw {
            key,
            bands: &map.bands,
            opacity: 1.0,
            display,
            smoothing,
            hillshade: Hillshade::default(),
            rivers: rivers(key.layer, display, on),
            window: key.kind == MapKind::Full,
            lines,
            blend: BlendMode::Normal,
            fit: self.fit_of(key),
        };
        Some((draw, *mask))
    }
}
