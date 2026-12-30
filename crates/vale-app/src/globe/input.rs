//! The tools, the pen, the previews, and the view of the globe.

use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{Pos2, Rect, pos2};
use vale_globe::math::{self, V3};
use vale_globe::view::Camera;
use vale_store::{LonLat, RasterDisplay, RasterId, Smoothing, Uuid};
use vale_terrain::{Mode, TrenchSide};

use super::brush::{Sample, slerp};
use super::combine::PolygonMode;
use super::draw::{AreaPreview, StackItem, TrenchAxis, toothed};
use super::paint::hides;
use super::snap::{Highlight, Run, Targets, Tracer};
use super::stops::{StopTargets, sea_of};
use super::{
    BrushLine, Globe, Input, LineStroke, PlacedPoint, StopKey, Tool, WorldView, reshape, snap,
    vector,
};

/// The largest angle between two drawn points of a highlight on the flat map.
const FLAT_STEP: f64 = std::f64::consts::PI / 180.0;

impl Globe {
    /// True if the brush is the tool and it can paint the heightmap. If
    /// not, a pen and the mouse move the view.
    pub fn brushing(&self) -> bool {
        self.tool == Tool::Brush && self.paintable
    }

    /// True if the line tool is the tool and it can draw in the selected
    /// layer.
    pub fn lining(&self) -> bool {
        self.tool == Tool::Line && self.lineable
    }

    /// True if the polygon tool is the tool and it can draw in the selected
    /// layer.
    pub fn filling(&self) -> bool {
        self.tool == Tool::Polygon && self.fillable
    }

    /// True if the line tool or the polygon tool can draw now.
    pub fn drawing(&self) -> bool {
        self.lining() || self.filling()
    }

    /// True if the point tool is the tool and it can place a point in the
    /// selected layer.
    pub fn placing(&self) -> bool {
        self.tool == Tool::Point && self.pointable
    }

    /// True if Split is the tool and it can split features of the selected
    /// layer.
    pub fn splitting(&self) -> bool {
        self.tool == Tool::Split && (self.lineable || self.fillable)
    }

    /// True if Vertex is the tool and it can edit features of the selected
    /// layer.
    pub fn vertexing(&self) -> bool {
        self.tool == Tool::Vertex && (self.lineable || self.fillable)
    }

    /// True if the Polygon brush is the tool and it can paint in the
    /// selected layer.
    pub fn sweeping(&self) -> bool {
        self.tool == Tool::PolygonBrush && self.fillable
    }

    /// True if a tool that takes a stroke on a vector layer can take one
    /// now.
    pub fn stroking(&self) -> bool {
        self.drawing() || self.splitting() || self.sweeping()
    }

    /// True if a tool that edits a vector layer can edit now.
    pub fn editing(&self) -> bool {
        self.stroking() || self.placing() || self.vertexing()
    }

    /// True if the Measure tool is the tool.
    pub fn measuring(&self) -> bool {
        self.tool == Tool::Measure
    }

    /// The place of the pointer that hovers over the canvas.
    pub fn input_pos(&self) -> Option<Pos2> {
        self.input.pos
    }

    /// True if a drag moves the view, and no other tool can work now.
    pub fn panning(&self) -> bool {
        let other = self.brushing() || self.editing() || self.measuring();
        !(other || self.sectioning() || self.selecting())
    }

    /// True if Cross section is the tool.
    pub fn sectioning(&self) -> bool {
        self.tool == Tool::Section
    }

    /// True if the Select tool is the tool.
    pub fn selecting(&self) -> bool {
        self.tool == Tool::Select
    }

    /// True if the tool snaps, so the snap targets are needed.
    pub fn snapping(&self) -> bool {
        self.editing() || self.measuring()
    }

    /// Records a tap of the Measure tool at a screen position on the world.
    pub fn measure_tap(&mut self, pos: Pos2) {
        self.measure_tap = self.unproject(pos).map(|dir| (pos, dir));
    }

    /// The last tap of the Measure tool.
    pub fn take_measure_tap(&mut self) -> Option<(Pos2, V3)> {
        self.measure_tap.take()
    }

    /// The point of the Measure tool at `dir`, snapped to the targets.
    pub fn measure_point(&self, dir: V3) -> crate::measure::MeasurePoint {
        let snap = self
            .targets
            .as_ref()
            .and_then(|t| t.snap(dir, self.radius(), &self.snap, None));
        let lonlat = |dir| {
            let (lon, lat) = math::dir_to_lonlat(dir);
            [lon, lat]
        };
        let (pos, exact) = match snap {
            Some(snap) => match snap.exact {
                Some(exact) => (exact, true),
                None => (lonlat(snap.dir), false),
            },
            None => (lonlat(dir), false),
        };
        crate::measure::MeasurePoint { pos, exact }
    }

    /// Starts a tap of the point tool.
    pub fn point_down(&mut self) {
        self.point_press = Some(None);
    }

    /// Moves the pen of the point tool.
    pub fn point_sample(&mut self, dir: Option<V3>) {
        if let Some(press) = &mut self.point_press {
            *press = dir;
        }
    }

    /// Ends the tap of the point tool. The point is where the pen comes
    /// up, snapped to the targets. `take_point` gives it.
    pub fn point_up(&mut self) {
        let Some(Some(dir)) = self.point_press.take() else {
            return;
        };
        let scale = self.radius();
        let snap = self
            .targets
            .as_ref()
            .and_then(|t| t.snap(dir, scale, &self.snap, None));
        self.point_done = Some(match snap {
            Some(snap) => PlacedPoint {
                dir: snap.dir,
                exact: snap.exact,
            },
            None => PlacedPoint { dir, exact: None },
        });
    }

    /// The position that a vertex at `from` of the feature `feature` moves
    /// to when it is dragged to `dir`, with the stored position of a vertex
    /// that it snaps to. With `shared`, the vertices at `from` of all
    /// features move, so none of them is a target.
    pub fn vertex_snap(&self, dir: V3, from: LonLat, feature: Uuid) -> (V3, Option<LonLat>) {
        let exclude = snap::Exclude::Vertex {
            at: from,
            feature: (!self.vertex.shared).then_some(feature),
        };
        let snap = self
            .targets
            .as_ref()
            .and_then(|t| t.snap_excluding(dir, self.radius(), &self.snap, &exclude));
        match snap {
            Some(snap) => (snap.dir, snap.exact),
            None => (dir, None),
        }
    }

    /// True while the pen of the point tool is down.
    pub fn point_pressed(&self) -> bool {
        self.point_press.is_some()
    }

    /// The last point that the point tool placed.
    pub fn take_point(&mut self) -> Option<PlacedPoint> {
        self.point_done.take()
    }

    /// Sets the snap targets of the visible vector layers.
    pub fn set_targets(&mut self, targets: Option<Arc<Targets>>) {
        self.vectors = targets;
        self.join_targets();
    }

    /// The snap targets of the visible vector layers.
    pub fn vector_targets(&self) -> Option<&Arc<Targets>> {
        self.vectors.as_ref()
    }

    /// Makes the snap targets of the color stops again where a raster layer
    /// changed. Each raster layer that the globe draws in the Bands display
    /// has targets while a tool that edits a vector layer is the tool.
    pub fn refresh_stops(&mut self) {
        let mut keys = Vec::new();
        let stack = self.stack.as_deref().unwrap_or_default();
        let drawn: Vec<(RasterId, f32, RasterDisplay, Smoothing)> = stack
            .iter()
            .filter_map(|item| match *item {
                StackItem::Raster {
                    id,
                    opacity,
                    display,
                    smoothing,
                    blend,
                    ..
                } => Some((id, hides(opacity, blend), display, smoothing)),
                StackItem::Vector(_) | StackItem::Image { .. } => None,
            })
            .filter(|&(id, ..)| self.source(id).is_some())
            .collect();
        // The layers below the top layer that hides them do not show.
        let start = drawn.iter().rposition(|l| l.1 >= 1.0).unwrap_or(0);
        for &(id, _, display, smoothing) in &drawn[start..] {
            let (Some(key), Some(map)) = (self.source(id), self.display_map(id)) else {
                continue;
            };
            if !self.snapping() || display != RasterDisplay::Bands {
                continue;
            }
            let bands = &map.bands;
            keys.push(StopKey {
                id,
                key,
                edits: self.edits,
                levels: (0..bands.stops().len()).map(|i| bands.limit(i)).collect(),
                smoothing,
                sea: sea_of(bands, smoothing),
            });
        }
        if keys.len() == self.stops.len() && keys.iter().zip(&self.stops).all(|(k, s)| *k == s.0) {
            return;
        }
        let mut old = std::mem::take(&mut self.stops);
        for key in keys {
            let built = match old.iter().position(|s| s.0 == key) {
                Some(i) => Some(old.swap_remove(i).1),
                None => {
                    let map = match self.draws_full(key.id) {
                        true => &self.map,
                        false => self.display_map(key.id).expect("a drawn layer"),
                    };
                    let levels = key.levels.iter().map(|&l| l / 65535.0);
                    let face_size = key.key.face_size;
                    let snapshot = map.snapshot();
                    let (smoothing, sea) = (key.smoothing, key.sea);
                    let built =
                        StopTargets::new(key.id, snapshot, face_size, smoothing, sea, levels);
                    built.map(Arc::new)
                }
            };
            if let Some(built) = built {
                self.stops.push((key, built));
            }
        }
        self.join_targets();
    }

    pub(super) fn join_targets(&mut self) {
        let stops: Vec<_> = self.stops.iter().map(|s| s.1.clone()).collect();
        self.targets = match (&self.vectors, stops.is_empty()) {
            (None, true) => None,
            (Some(vectors), true) => Some(vectors.clone()),
            (vectors, false) => {
                let layers = vectors.as_ref().map(|v| v.layers().to_vec());
                Some(Arc::new(Targets::new(layers.unwrap_or_default(), stops)))
            }
        };
    }

    /// Starts a stroke of the line or polygon tool.
    pub fn line_down(&mut self) {
        let scale = self.radius();
        let targets = self.targets.clone().zip(self.draw_layer);
        let snap = &self.snap;
        let tracer = targets
            .filter(|_| !self.sweeping())
            .map(|(t, layer)| Tracer::new(t, snap.clone(), scale, layer));
        self.line_stroke = Some(LineStroke {
            screen: Vec::new(),
            dirs: Vec::new(),
            pressure: Vec::new(),
            scale,
            off: false,
            tracer,
            runs: Vec::new(),
            reshape: None,
            mode: self.line.polygon_mode,
            split: self.splitting(),
            sweep: self.sweeping(),
        });
    }

    /// Reads the keys during a stroke of the polygon tool. Shift chooses
    /// Add, and Option chooses Subtract, until the pen comes up.
    pub fn line_keys(&mut self, shift: bool, option: bool) {
        let Some(stroke) = self.line_stroke.as_mut() else {
            return;
        };
        if shift {
            stroke.mode = PolygonMode::Add;
        } else if option {
            stroke.mode = PolygonMode::Subtract;
        }
    }

    /// Adds one sample to the stroke of the line or polygon tool. The stroke ends at
    /// the first sample off the world. `pressure` is from 0 to 1.
    pub fn line_sample(&mut self, pos: Pos2, dir: Option<V3>, pressure: f32) {
        let first = self.line_stroke.as_ref().is_some_and(|s| s.dirs.is_empty());
        let reshape = match (dir, &self.targets, self.draw_layer) {
            (Some(dir), Some(targets), Some(layer))
                if first
                    && self.line.reshape
                    && self.line.polygon_mode == PolygonMode::New
                    && !self.splitting()
                    && !self.sweeping() =>
            {
                let scale = self.radius();
                targets.reshape(layer, dir, scale, reshape::REACH / scale)
            }
            _ => None,
        };
        let Some(stroke) = self.line_stroke.as_mut().filter(|s| !s.off) else {
            return;
        };
        if let Some(uuid) = reshape {
            stroke.reshape = Some(uuid);
            stroke.tracer = stroke.tracer.take().map(|t| t.excluding(uuid));
        }
        match dir {
            Some(dir) => {
                stroke.screen.push(pos);
                stroke.dirs.push(dir);
                stroke.pressure.push(pressure);
                if let Some(tracer) = &mut stroke.tracer {
                    tracer.push(dir);
                }
            }
            None => stroke.off = !stroke.dirs.is_empty(),
        }
    }

    /// Ends the stroke of the line or polygon tool. `take_line` gives it.
    pub fn line_up(&mut self) {
        self.line_done = self.line_stroke.take().map(|mut stroke| {
            stroke.runs = match stroke.tracer.take() {
                Some(tracer) => tracer.finish(),
                None => vec![Run::Free(stroke.dirs.clone())],
            };
            stroke
        });
    }

    /// The target that the stroke of the line or polygon tool snaps to or traces now.
    /// Before the stroke, it is the point where a stroke from the pen or
    /// the mouse starts.
    pub fn snap_highlight(&self) -> Option<Highlight> {
        if let Some(stroke) = &self.line_stroke {
            return stroke.tracer.as_ref()?.highlight();
        }
        if self.measuring() {
            let dir = self.unproject(self.input.pos?)?;
            let snap = self
                .targets
                .as_ref()?
                .snap(dir, self.radius(), &self.snap, None)?;
            return Some(Highlight {
                span: Vec::new(),
                point: Some(snap.dir),
            });
        }
        if !self.editing() || self.vertexing() || self.sweeping() {
            return None;
        }
        let dir = self.unproject(self.input.pos?)?;
        let targets = self.targets.as_ref()?;
        let point = targets.start(self.draw_layer?, dir, self.radius(), &self.snap)?;
        Some(Highlight {
            span: Vec::new(),
            point: Some(point),
        })
    }

    /// The stroke of the line or polygon tool while the pen is down, in screen points.
    pub fn line_preview(&self) -> Option<&[Pos2]> {
        self.line_stroke.as_ref().map(|s| s.screen.as_slice())
    }

    /// The held area of the Mountains, Basin, Island, Compress, or Tilt mode,
    /// or the area of a stroke of the Land mode while the pen is down, the
    /// band of an Add stroke while the pen is down, and the rivers of a
    /// basin with the river that the pen draws. A Subtract stroke shows only
    /// as the cut in the outline of the area.
    pub fn area_preview(&self) -> Option<AreaPreview> {
        let modes = matches!(
            self.brush.mode,
            Mode::Mountains | Mode::Basin | Mode::Island | Mode::Compress | Mode::Tilt | Mode::Land
        );
        if self.tool != Tool::Brush || !modes {
            return None;
        }
        let active = self
            .stroke
            .as_ref()
            .filter(|a| !a.ended || a.held.is_some())?;
        let rings = |rings: &[Vec<snap::PathVertex>]| -> Vec<Vec<Pos2>> {
            (rings.iter())
                .flat_map(|ring| self.ring_lines(&ring.iter().map(|v| v.dir()).collect::<Vec<_>>()))
                .collect()
        };
        let (paint, rivers) = match (&active.mountains, &active.basin) {
            (Some(mountains), _) => (&mountains.paint, Vec::new()),
            (None, Some(basin)) => {
                let kept = basin.rivers[..basin.river_count()].iter();
                let drawing = (basin.river && !active.ended).then_some(&basin.drawing);
                let rivers = kept.chain(drawing);
                let rivers = rivers.flat_map(|r| self.preview_lines(r)).collect();
                (&basin.paint, rivers)
            }
            (None, None) => return None,
        };
        let band = if active.ended || paint.subtract {
            Vec::new()
        } else {
            rings(&paint.band)
        };
        Some(AreaPreview {
            outline: rings(&paint.area),
            band,
            rivers,
        })
    }

    /// The stroke of the Polygon brush in New or Add while the pen is down:
    /// each sample in screen points, with the brush radius there in points.
    /// A Subtract stroke shows only as the cut in the polygons.
    pub fn sweep_preview(&self) -> Option<Vec<(Pos2, f32)>> {
        let stroke =
            (self.line_stroke.as_ref()).filter(|s| s.sweep && s.mode != PolygonMode::Subtract)?;
        let size = self.line.brush_size;
        Some(
            stroke
                .screen
                .iter()
                .zip(&stroke.pressure)
                .map(|(&p, &f)| (p, size * f))
                .collect(),
        )
    }

    /// The samples, the pressure, and the scale of a Subtract stroke of the
    /// Polygon brush while the pen is down.
    pub fn erase_stroke(&self) -> Option<(&[V3], &[f32], f64)> {
        let stroke =
            (self.line_stroke.as_ref()).filter(|s| s.sweep && s.mode == PolygonMode::Subtract)?;
        Some((&stroke.dirs, &stroke.pressure, stroke.scale))
    }

    /// The mode of the stroke while the pen is down.
    pub fn stroke_mode(&self) -> Option<PolygonMode> {
        self.line_stroke.as_ref().map(|s| s.mode)
    }

    /// The feature that the stroke of the line or polygon tool reshapes.
    pub fn reshape_preview(&self) -> Option<Uuid> {
        let stroke = self.line_stroke.as_ref()?;
        stroke.reshape.filter(|_| stroke.mode == PolygonMode::New)
    }

    /// The center line of an ocean ridge or a trench in screen points, while
    /// the pen draws it and while it is held, or the line of a hotspot track
    /// or an island chain while the pen draws it.
    pub fn ridge_preview(&self) -> Option<Vec<Pos2>> {
        let active = self
            .stroke
            .as_ref()
            .filter(|a| !a.ended || a.held.is_some())?;
        if let Some(island) = &active.island {
            let pen = self.input.pos.filter(|_| !active.ended);
            let mut points: Vec<Pos2> = Vec::new();
            for pos in (island.points.iter())
                .filter_map(|&dir| self.project(dir))
                .chain(pen)
            {
                match points.last() {
                    Some(last) if last.distance(pos) < 1.5 => {}
                    _ => points.push(pos),
                }
            }
            return Some(points);
        }
        let ridge = active.ridge.as_ref()?;
        if matches!(ridge.line, BrushLine::Range(_)) {
            return None;
        }
        let mut points: Vec<Pos2> = Vec::new();
        let pen = self
            .input
            .pos
            .filter(|_| !active.ended && ridge.guide.is_none());
        for pos in ridge
            .points
            .iter()
            .filter_map(|&(dir, _)| self.project(dir))
            .chain(pen)
        {
            match points.last() {
                Some(last) if last.distance(pos) < 1.5 => {}
                _ => points.push(pos),
            }
        }
        Some(points)
    }

    /// The axis of a trench in screen points, while the pen draws it and
    /// while it is held, with teeth on the side of the overriding plate, as
    /// on a map of a subduction zone.
    pub fn trench_axis(&self) -> Option<TrenchAxis> {
        let trench = self.stroke.as_ref().and_then(|a| a.ridge.as_ref());
        if !trench.is_some_and(|r| matches!(r.line, BrushLine::Trench(_))) {
            return None;
        }
        let axis = self.ridge_preview().filter(|a| a.len() > 1)?;
        let left = self.brush.trench_side == TrenchSide::Left;
        Some(toothed(&axis, left))
    }

    /// The teeth of `trench_axis`.
    pub fn trench_teeth(&self) -> Vec<[Pos2; 3]> {
        self.trench_axis().map(|a| a.teeth).unwrap_or_default()
    }

    /// Moves the overriding plate of the trench mode to the other side of
    /// the line. A held trench follows.
    pub fn flip_trench(&mut self) {
        self.brush.flip_trench_side();
    }

    /// The drawn fracture zones of a held ocean ridge in screen points, and
    /// the one that the pen draws, which ends at the pen.
    pub fn fracture_preview(&self) -> Vec<Vec<Pos2>> {
        let active = self.stroke.as_ref().filter(|a| a.held.is_some());
        let Some(ridge) = active.and_then(|a| a.ridge.as_ref()) else {
            return Vec::new();
        };
        let BrushLine::Ridge(line) = &ridge.line else {
            return Vec::new();
        };
        let screen = |dirs: &[V3], pen: Option<Pos2>| -> Vec<Pos2> {
            let mut points: Vec<Pos2> = Vec::new();
            for pos in dirs.iter().filter_map(|&dir| self.project(dir)).chain(pen) {
                match points.last() {
                    Some(last) if last.distance(pos) < 1.5 => {}
                    _ => points.push(pos),
                }
            }
            points
        };
        let mut lines: Vec<Vec<Pos2>> = line
            .guide_strokes()
            .iter()
            .map(|g| screen(g, None))
            .collect();
        if let Some(guide) = &ridge.guide {
            lines.push(screen(guide, self.input.pos));
        }
        lines
    }

    /// The last stroke of the line or polygon tool that ended.
    pub fn take_line(&mut self) -> Option<LineStroke> {
        self.line_done.take()
    }

    /// Starts a stroke. While the stroke before it shows its work, or if the
    /// shaders are not ready, the pen does nothing until it goes up.
    pub fn pen_down(&mut self) {
        self.refused = self.finishing().is_some() || self.refuse_brush();
        if !self.refused {
            self.inputs.push_back(Input::Down);
        }
    }

    /// Adds one sample to the stroke. `time` is the start of the frame that
    /// read the sample.
    pub fn pen_sample(&mut self, sample: Sample, time: Instant) {
        if !self.refused {
            self.inputs.push_back(Input::Sample(sample, time));
        }
    }

    pub fn pen_up(&mut self) {
        if std::mem::take(&mut self.refused) {
            return;
        }
        self.inputs.push_back(Input::Up);
    }

    /// The size of one radian on screen, in points. On the globe, this is
    /// the radius of the globe. On the flat map, it is true where the
    /// projection has its true scale.
    pub fn radius(&self) -> f64 {
        match self.world_view {
            WorldView::Globe => self.view.radius(self.rect),
            WorldView::Flat => self.flat.scale(self.rect),
        }
    }

    /// The world direction under a screen position, or `None` off the world.
    pub fn unproject(&self, pos: Pos2) -> Option<V3> {
        match self.world_view {
            WorldView::Globe => self.view.unproject(self.rect, pos),
            WorldView::Flat => self.flat.unproject(self.rect, pos),
        }
    }

    /// The screen position of a world direction, or `None` if it does not
    /// show.
    pub fn project(&self, dir: V3) -> Option<Pos2> {
        match self.world_view {
            WorldView::Globe => self.view.project(self.rect, dir),
            WorldView::Flat => self.flat.project(self.rect, dir),
        }
    }

    /// The parts on screen of a path of great-circle arcs. On the flat map, a
    /// path breaks where it crosses the edge of the map.
    pub fn screen_lines(&self, rect: Rect, pixels_per_point: f32, path: &[V3]) -> Vec<Vec<Pos2>> {
        match self.world_view {
            WorldView::Globe => {
                let view = &self.view;
                let radius = view.radius(rect);
                let step = vector::step(radius * f64::from(pixels_per_point));
                let center = rect.center();
                let to_screen = |p: &vector::P2| {
                    pos2(
                        center.x + (p[0] * radius) as f32,
                        center.y - (p[1] * radius) as f32,
                    )
                };
                vector::clip_line(&view.rot, path, step)
                    .iter()
                    .map(|part| part.iter().map(to_screen).collect())
                    .collect()
            }
            WorldView::Flat => {
                let flat = &self.flat;
                let mut part: Vec<Pos2> = Vec::new();
                let mut parts = Vec::new();
                for pair in path.windows(2) {
                    let n = (math::angle(pair[0], pair[1]) / FLAT_STEP).ceil().max(1.0) as usize;
                    let start = usize::from(!part.is_empty());
                    for i in start..=n {
                        let d = slerp(pair[0], pair[1], i as f64 / n as f64);
                        match flat.project(rect, d) {
                            Some(pos) => {
                                let jump = part.last().is_some_and(|last: &Pos2| {
                                    (pos.x - last.x).abs() > flat.map_width(rect) / 2.0
                                });
                                if jump {
                                    parts.push(std::mem::take(&mut part));
                                }
                                part.push(pos);
                            }
                            None => parts.push(std::mem::take(&mut part)),
                        }
                    }
                }
                parts.push(part);
                parts.retain(|p| p.len() > 1);
                parts
            }
        }
    }

    /// The parts on screen of a line of a preview. A point closer to the
    /// last point than 1.5 points is left out, but not the end of a part.
    fn preview_lines(&self, path: &[V3]) -> Vec<Vec<Pos2>> {
        let mut parts = self.screen_lines(self.rect, 1.0, path);
        for part in &mut parts {
            let end = part[part.len() - 1];
            part.dedup_by(|pos, last| last.distance(*pos) < 1.5);
            if part.len() > 1 {
                part.pop();
            }
            part.push(end);
        }
        parts
    }

    /// The parts on screen of a ring of a preview. If the whole ring shows,
    /// its one part ends at its first point.
    pub(super) fn ring_lines(&self, ring: &[V3]) -> Vec<Vec<Pos2>> {
        if ring.len() < 3 {
            return Vec::new();
        }
        let mut path = ring.to_vec();
        match ring.iter().position(|&dir| self.project(dir).is_none()) {
            // The path starts out of view, so no part ends at its start.
            Some(hidden) => path.rotate_left(hidden),
            // The path starts in the middle of an edge, so no corner is at
            // the ends of the line.
            None => {
                path.rotate_left(1);
                path.insert(0, slerp(ring[0], ring[1], 0.5));
            }
        }
        path.push(path[0]);
        self.preview_lines(&path)
    }

    /// Moves the view, so the place at the screen position `from` goes to
    /// `to`.
    pub fn move_place(&mut self, from: Pos2, to: Pos2) {
        match self.world_view {
            WorldView::Globe => self.view.gesture(self.rect, from, to, 1.0, 0.0),
            WorldView::Flat => self.flat.gesture(self.rect, from, to, 1.0, 0.0),
        }
    }

    /// Sets the flatten level from the heightmap at a place. During a stroke
    /// the heightmap is behind the GPU, and the level does not change.
    pub fn pick(&mut self, dir: Option<V3>) {
        if let Some(dir) = dir.filter(|_| !self.busy()) {
            self.brush.flatten_level = Some(self.map.sample(dir));
            self.pick_level = false;
        }
    }
}
