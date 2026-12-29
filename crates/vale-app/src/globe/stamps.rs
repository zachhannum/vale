//! The stamps, the uniforms, and the rivers that the globe sends to the GPU.

use std::time::Instant;

use vale_globe::frame::FramePlace;
use vale_globe::gpu::{LayerKey, MapKey, MapKind, Op, Uniforms};
use vale_globe::math::V3;
use vale_globe::preview::{self, band_uniforms, line_uniforms};
use vale_store::RasterId;
use vale_terrain::{ChannelWindow, TexelRect, max_level};

use super::brush::{FRAME_PASSES, FRAME_TEXELS, plan_texels};
use super::draw::union;
use super::paint::{LayerDraw, light, point_scale};
use super::stops::{Lod, coast_of, edge_stops, sea_of, unfit};
use super::{Canvas, Globe, Mountaining, NO_MAP, WorldView, level_fit, rect_texels};

impl Globe {
    /// Sends the stamps of this frame to the GPU. After the last stamp of a
    /// stroke and the last step of an erode, uplift, seamounts, or
    /// plateau stroke, asks for the texels that the stroke changed.
    /// `in_flight`: the GPU still works on an earlier frame.
    #[tracing::instrument(name = "globe.send_stamps", skip_all)]
    pub(super) fn send_stamps(&mut self, now: Instant, in_flight: bool) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        if !active.ended || !self.backlog.is_empty() {
            self.stats.frame(active.id, now);
        }
        let frame = self.backlog.take_frame();
        if !frame.is_empty() {
            let texels = frame.iter().map(|(plan, _)| plan_texels(plan)).sum();
            self.stats.stamps(active.id, frame.len(), texels);
        }
        for (plan, time) in frame {
            for (touched, rect) in active.touched.iter_mut().zip(plan.rects) {
                if let Some(rect) = rect {
                    *touched = Some(union(*touched, rect));
                }
            }
            let (plan, stroke) = (Box::new(plan), active.id);
            self.link.push(tag, Op::Stamp { plan, stroke, time });
        }
        let sync = self.rivers.sync();
        if let Some(sea) = &mut active.sea {
            sea.poll(now);
            sea.take_step(sync);
            if !in_flight {
                sea.lay_line(active.sampled.unwrap_or(now));
            }
            let (mut passes, mut texels, mut count) = (0, 0, 0);
            while let Some((plan, _)) = sea.plans.front() {
                let more = plan.rects().iter().flatten().count();
                let more_texels = rect_texels(plan.rects());
                let full = passes + more > FRAME_PASSES || texels + more_texels > FRAME_TEXELS;
                if full && count > 0 {
                    break;
                }
                let Some((plan, time)) = sea.plans.pop_front() else {
                    break;
                };
                (passes, texels, count) = (passes + more, texels + more_texels, count + 1);
                for (touched, rect) in active.touched.iter_mut().zip(plan.rects()) {
                    if let Some(rect) = *rect {
                        *touched = Some(union(*touched, rect));
                    }
                }
                let stroke = active.id;
                self.link.push(tag, Op::Sea { plan, stroke, time });
            }
            if count > 0 {
                self.stats.stamps(active.id, count, texels);
            }
            if let Some(step) = sea.ask_step(&self.map, now, active.ended, sync) {
                if self.pen_steps.0 != active.id {
                    self.pen_steps = (active.id, Vec::new());
                }
                self.pen_steps.1.push(step);
            }
        }
        self.stats.backlog = self.backlog.len();
        if !active.ended || !self.backlog.is_empty() || active.reading.is_some() {
            return;
        }
        // The readback follows the last step in the queue.
        if let Some(erode) = &active.erode
            && (!erode.brushes.is_empty()
                || erode.begun != erode.refined
                || erode.playing.is_some()
                || self.eroder.pending())
        {
            return;
        }
        if let Some(uplift) = &active.uplift
            && (!uplift.stamps.is_empty() || self.eroder.pending())
        {
            return;
        }
        // The readback of a range stroke follows its held steps, so one undo
        // step has the whole stroke.
        if let Some(ridge) = &active.ridge
            && (!ridge.finished() || ridge.range.as_ref().is_some_and(|r| !r.done))
        {
            return;
        }
        // The readback of a Mountains area follows the build of its last
        // area, and the readback of an island follows its erosion, so one
        // undo step has each stroke of the area.
        if active.mountains.as_ref().is_some_and(Mountaining::working) {
            return;
        }
        // The readback of a margin stroke follows its erosion step, and the
        // readback of a seamounts or a plateau stroke follows its last step,
        // so one undo step has the whole stroke.
        if active.sea.as_ref().is_some_and(|s| {
            !s.plans.is_empty() || s.waiting() || s.erosion.as_ref().is_some_and(|e| !e.done)
        }) {
            return;
        }
        // The readback of a basin follows its texels.
        if active.basin.as_ref().is_some_and(|b| !b.idle()) {
            return;
        }
        // The readback of an island chain stroke follows its texels.
        if active.island.as_ref().is_some_and(|i| !i.done) {
            return;
        }
        // The readback of a folds stroke follows its texels.
        if active.folds.as_ref().is_some_and(|f| !f.done) {
            return;
        }
        // A held stroke waits for `apply_held`.
        if active.held.is_some() {
            return;
        }
        let rects = active.touched.iter().enumerate();
        let rects: Vec<(usize, TexelRect)> = rects.filter_map(|(f, r)| Some((f, (*r)?))).collect();
        if rects.is_empty() {
            // A folds stroke can change only the rock.
            if let Some(rock) = self.stroke_rock() {
                self.map.set_rock(Some(rock));
            }
            self.edits += u64::from(self.map.end_stroke());
            self.stroke = None;
            return;
        }
        active.reading = Some(rects.len());
        for (face, rect) in rects {
            let (stroke, face) = (active.id, face as u32);
            self.link.push(tag, Op::Readback { stroke, face, rect });
        }
    }

    /// The uniforms of one pass. `layer` is the raster layer of a layer
    /// pass.
    pub(super) fn uniforms(
        &self,
        canvas: Canvas,
        layer: Option<&LayerDraw>,
        graticule: bool,
        frame: Option<&FramePlace>,
    ) -> Uniforms {
        let row = |r: V3| [r[0] as f32, r[1] as f32, r[2] as f32, 0.0];
        let center = self.rect.center();
        let radius = self.radius() as f32;
        let (zoom, flat_center) = match (frame, self.world_view) {
            (Some(frame), _) => (1.0, frame.map_center),
            (None, WorldView::Globe) => (self.view.zoom, [0.0; 2]),
            (None, WorldView::Flat) => {
                let center = self.flat.center;
                (self.flat.zoom, [center.x as f32, center.y as f32])
            }
        };
        let pixels_per_point = canvas.pixels_per_point;
        let scale = point_scale(pixels_per_point, frame);
        let fit = layer.and_then(|layer| layer.fit);
        let rivers = layer
            .and_then(|layer| layer.rivers)
            .filter(|_| fit.is_none());
        let sea = layer.map_or(0.0, |layer| coast_of(layer.bands) as f32);
        let window = self.window.as_deref();
        let window = window.filter(|_| rivers.is_some() && layer.is_some_and(|l| l.window));
        let (window, cell) = match window.map(ChannelWindow::window) {
            Some(w) => ([1.0, w.face as f32, w.x0 as f32, w.y0 as f32], w.cell),
            None => ([0.0; 4], 1),
        };
        let (flow, flow_look) = match layer {
            Some(layer) if rivers.is_some() && layer.window => {
                self.flow.uniforms(self.preview.river_width)
            }
            _ => Default::default(),
        };
        let window_size = (2 * vale_terrain::WINDOW_CELLS) as f32;
        let graticule_degrees: f64 = if !graticule {
            0.0
        } else if zoom < 3.0 {
            15.0
        } else if zoom < 12.0 {
            5.0
        } else {
            1.0
        };
        let (bands, band_count) = match layer {
            Some(layer) => band_uniforms(layer.bands),
            None => ([[[0.0; 4]; 3]; preview::BAND_SLOTS], 0),
        };
        let lines = match layer {
            Some(layer) if layer.lines => line_uniforms(layer.bands, scale),
            _ => [[[0.0; 4]; 2]; preview::LINE_SLOTS],
        };
        let color = |c: eframe::egui::Color32| {
            let [r, g, b] = [c.r(), c.g(), c.b()].map(|c| f32::from(c) / 255.0);
            [r, g, b, 1.0]
        };
        let lod = layer.map(|layer| {
            let size = layer.key.face_size;
            match frame {
                // A map frame smooths by the scale of the page, so the zoom
                // of the screen does not change it.
                Some(frame) => {
                    let sea = sea_of(layer.bands, layer.smoothing);
                    Lod::of(layer.smoothing, sea, frame.points_per_radian, size)
                }
                None => self.lod_of(layer.smoothing, layer.bands, size),
            }
        });
        let texel_points = lod.map_or(0.0, |lod| lod.texel_points);
        let detail = match layer.zip(lod) {
            Some((layer, lod)) => {
                let size = layer.key.face_size;
                let max = match layer.key.kind {
                    // A detail map has only the levels in its tiles.
                    MapKind::Detail { levels, .. } => max_level(size).min(levels - 1),
                    _ => max_level(size),
                };
                let lod = lod.min(f64::from(max));
                let [land, sea_lod, depth] = [lod.land, lod.sea_lod, lod.depth];
                // The raw levels of an image under fit have no sea blend.
                let depth = if fit.is_some() { -1.0 } else { depth as f32 };
                [land as f32, max as f32, sea_lod as f32, depth]
            }
            None => [0.0, 0.0, 0.0, -1.0],
        };
        let stops = layer.map_or(Vec::new(), |layer| edge_stops(layer.bands, layer.display));
        // The shader finds the edges in the stored levels.
        let stops = match fit {
            Some(fit) => unfit(&stops, fit),
            None => stops,
        };
        let edge_stops = preview::stop_uniforms(&stops);
        Uniforms {
            rot: self.view.rot.0.map(row),
            globe: match frame {
                Some(frame) => [
                    frame.center[0],
                    frame.center[1],
                    frame.units_to_pixels,
                    pixels_per_point,
                ],
                None => [
                    center.x * scale,
                    center.y * scale,
                    radius * scale,
                    pixels_per_point,
                ],
            },
            params: [
                layer.map_or(1.0, |layer| layer.key.face_size as f32),
                graticule_degrees.to_radians() as f32,
                preview::mode(layer.map_or(self.preview.display, |layer| layer.display)),
                band_count as f32,
            ],
            flat: [
                sea,
                rivers.map_or(0.0, |size| size as f32),
                flat_center[0],
                flat_center[1],
            ],
            screen: [0.0; 4],
            window,
            rivers: [
                cell as f32,
                window_size,
                self.preview.river_width * scale,
                self.preview.river_opacity,
            ],
            layer: [
                layer.map_or(1.0, |layer| layer.opacity),
                0.0,
                if fit.is_some() { 1.0 } else { 0.0 },
                0.0,
            ],
            shade: match layer {
                Some(layer) => {
                    let radius_m = self.world_km * 1000.0;
                    let range = layer.bands.max() - layer.bands.min();
                    let relief = (range / radius_m) as f32;
                    let h = &layer.hillshade;
                    let opacity = if h.on { h.opacity.clamp(0.0, 1.0) } else { 0.0 };
                    let highlights = if h.highlights { 1.0 } else { 0.0 };
                    [opacity, highlights, relief, radius_m as f32]
                }
                None => [0.0; 4],
            },
            light: layer.map_or([0.0, 0.0, 1.0, 1.0], |layer| light(&layer.hillshade)),
            shadow: match layer {
                Some(layer) => {
                    let [r, g, b] = layer.hillshade.color;
                    color(eframe::egui::Color32::from_rgb(r, g, b))
                }
                None => [0.0; 4],
            },
            ground: color(crate::ui::pad::theme::ground()),
            back: color(canvas.background),
            detail,
            edges: [0.0; 4],
            turn: {
                let (sin, cos) = frame.map_or(0.0, |frame| frame.rotation).sin_cos();
                let blend = layer.map_or(0, |layer| layer.blend.index());
                [cos as f32, sin as f32, blend as f32, 0.0]
            },
            range: [0.0; 4],
            fit_greys: fit.map_or([0.0; 4], |fit| fit[0]),
            fit: fit.map_or([0.0; 4], |fit| fit[1]),
            bands,
            lines,
            edge_info: [stops.len() as f32, texel_points as f32, 0.0, 0.0],
            edge_stops,
            flow,
            flow_look,
        }
    }

    /// The fit that a pass of the heightmap `key` applies: the fit of the
    /// layer under fit, for its full heightmap.
    pub(super) fn fit_of(&self, key: MapKey) -> Option<level_fit::FitUniform> {
        let fitting = self.fitting().filter(|id| Some(*id) == self.raster);
        fitting
            .and(self.fit_uniform)
            .filter(|_| Some(key) == self.full)
    }

    /// The heightmap on the GPU that the globe draws a raster layer from:
    /// the full heightmap of the layer that the brush paints, or else the
    /// reduced copy. `None`: the GPU does not have each texel of the layer.
    pub(super) fn source(&self, id: RasterId) -> Option<MapKey> {
        if self.draws_full(id) {
            return self.full;
        }
        let layer = self.layer(id)?;
        let copy = layer.copy.as_ref()?;
        copy.loaded.then_some(copy.key).or(layer.old_copy)
    }

    /// The layer that the brush paints, if its rivers are in the picture.
    pub(super) fn river_layer(&self) -> Option<LayerKey> {
        match (self.raster, &self.stack) {
            (Some(id), _) if self.shows_rivers(id) => Some(LayerKey::Raster(id)),
            (None, None) => Some(LayerKey::Solo),
            _ => None,
        }
    }

    /// Sends the channel map of each layer that the GPU does not have, and
    /// returns the layers that have rivers in the picture, each with the
    /// size of its channel map. The rivers of the layer that the brush
    /// paints are those of the brush.
    pub(super) fn send_rivers(&mut self) -> Vec<(LayerKey, usize)> {
        let key = |layer| MapKey { layer, ..NO_MAP };
        let mut out = Vec::new();
        let brush = self.river_layer();
        match (brush, &self.channels) {
            (Some(layer), Some(channels)) if self.height => {
                if !std::mem::replace(&mut self.channels_sent, true) {
                    let op = Op::LayerChannels(channels.clone());
                    self.link.push(key(layer), op);
                }
                out.push((layer, channels.size()));
            }
            _ => self.channels_sent = false,
        }
        for layer in &mut self.layers {
            let Some(rivers) = &mut layer.rivers else {
                continue;
            };
            let Some(channels) = &rivers.channels else {
                continue;
            };
            let layer = LayerKey::Raster(layer.id);
            if !std::mem::replace(&mut rivers.sent, true) {
                self.link
                    .push(key(layer), Op::LayerChannels(channels.clone()));
            }
            out.push((layer, channels.size()));
        }
        out
    }
}
