//! The steps of each feature brush of the globe.

use std::sync::Arc;
use std::time::Instant;

use vale_globe::gpu::{LineOp, Op};
use vale_terrain::{
    BELT_BRANCHING, BELT_ERODE_GAIN, Mode, RisingSpec, RisingStroke, RockMap, WindowHeights,
    hotspot_windows, margin_window, trench_window,
};

use super::draw::union;
use super::erode::{Ground, Lift, Rise, Rising, near_side, range_window};
use super::folds::Folded;
use super::island::{Relief, ReliefArea};
use super::islands::ChainErosion;
use super::mountains::Step as MountainStep;
use super::{
    AREA_GAP, BrushLine, Globe, LINE_TEXELS_PER_FRAME, PARTICLE_STEP_MYR, Ridging, area,
    line_pieces, restore,
};

/// The early work of an island chain goes on each time the line is this many
/// brush radii longer.
const EARLY_STEP: f64 = 0.25;

impl Globe {
    /// Sends the ocean ridge, the range, or the trench of the new points of
    /// the line to the GPU. Each plan goes with the ground from before the
    /// stroke, which the heightmap holds until the texels of the stroke come
    /// back.
    ///
    /// The plans of a frame go after the GPU did the plans before them, and
    /// they hold at most `LINE_TEXELS_PER_FRAME` texels after the first
    /// one. An ocean ridge, a trench, and a hotspot track go to the GPU after
    /// the pen goes up.
    #[tracing::instrument(name = "globe.ridge", skip_all)]
    pub(super) fn ridge(&mut self, now: Instant, in_flight: bool) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(ridge) = &mut active.ridge else {
            return;
        };
        let later = active.held.is_some() || matches!(ridge.line, BrushLine::Hotspot(_));
        if in_flight || (later && !active.ended) {
            return;
        }
        let time = active.sampled.unwrap_or(now);
        let mut texels = 0;
        while !ridge.all_sent() && texels < LINE_TEXELS_PER_FRAME {
            let plan = match ridge.pieces.pop_front() {
                Some(piece) => piece,
                None => {
                    let (plan, end) =
                        tracing::info_span!("line.plan").in_scope(|| ridge.line.plan(ridge.sent));
                    ridge.sent = end;
                    match plan {
                        LineOp::Ridge(plan) => {
                            let pieces = line_pieces(&*plan, |p| &mut p.line, later);
                            ridge.pieces.extend(pieces.map(LineOp::Ridge));
                            continue;
                        }
                        LineOp::Hotspot(plan) => {
                            let pieces = line_pieces(&*plan, |p| &mut p.line, later);
                            ridge.pieces.extend(pieces.map(LineOp::Hotspot));
                            continue;
                        }
                        LineOp::Trench(plan) => {
                            let pieces = line_pieces(&*plan, |p| &mut p.line, later);
                            ridge.pieces.extend(pieces.map(LineOp::Trench));
                            continue;
                        }
                        plan => plan,
                    }
                }
            };
            let mut ground = Vec::new();
            for (face, rect) in plan.rects().iter().enumerate() {
                let Some(rect) = *rect else { continue };
                active.touched[face] = Some(union(active.touched[face], rect));
                let mut data = Vec::new();
                tracing::info_span!("heightmap.read_rect")
                    .in_scope(|| self.map.read_rect(face, rect, &mut data));
                ground.push((face as u32, rect, data));
            }
            if ground.is_empty() {
                continue;
            }
            let count: usize = ground.iter().map(|(_, _, data)| data.len()).sum();
            texels += count;
            self.stats.stamps(active.id, 1, count as u64);
            tracing::info!(texels = count, queued = ridge.pieces.len(), "line.push");
            let stroke = active.id;
            let op = Op::Line {
                plan,
                ground,
                stroke,
                time,
            };
            self.link.push(tag, op);
        }
    }

    /// Holds the erode step of a range stroke that arrived. Then asks for
    /// the steps of the part of the line that new points no longer change.
    /// After the last plan and the last step, sends the held steps to the
    /// GPU. One request is in work at a time.
    pub(super) fn range(&mut self) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(Ridging {
            line: BrushLine::Range(line),
            sent,
            range: Some(range),
            ..
        }) = &mut active.ridge
        else {
            return;
        };
        if range.done {
            return;
        }
        // The worker gives many steps for one request with particles.
        let steps = if range.particles { usize::MAX } else { 1 };
        for _ in 0..steps {
            let Some(step) = self.eroder.poll() else {
                break;
            };
            if step.is_empty() {
                continue;
            }
            for (touched, rect) in active.touched.iter_mut().zip(step.rects()) {
                if let Some(rect) = rect {
                    *touched = Some(union(*touched, rect));
                }
            }
            let last = range.held.last_mut().and_then(Arc::get_mut);
            if !last.is_some_and(|last| last.merge(&step)) {
                range.held.push(step);
            }
        }
        if self.eroder.pending() {
            return;
        }
        let all = active.ended && *sent == line.len();
        let settled = if all { line.length() } else { line.settled() };
        let spec = line.spec();
        if range.particles {
            let more = settled - range.lifted >= 0.5 * spec.radius;
            if (all && !range.all_asked) || (more && !all) {
                if !range.begun {
                    range.begun = true;
                    let spec = RisingSpec {
                        settings: self.brush.particle_settings(PARTICLE_STEP_MYR),
                        erosion: self.brush.erosion.clamp(0.0, 1.0),
                        branching: (self.world_seed, BELT_BRANCHING),
                        limits: spec.limits,
                        world_km: self.world_km,
                    };
                    self.eroder
                        .begin_rising(RisingStroke::new(self.map.snapshot(), spec));
                    let strata = active.layering.as_mut().and_then(|l| l.strata.take());
                    if let Some(strata) = strata {
                        self.eroder.begin_strata(strata);
                    }
                }
                range.lifted = settled;
                range.all_asked = all;
                self.eroder
                    .request_rising(Rising::Range(Arc::new(line.clone()), all));
                return;
            }
        } else if settled - range.lifted >= spec.radius || (all && settled > range.lifted) {
            let u = range.lifted..settled;
            let brushes = line.brushes(u.clone());
            let Some(center) = brushes.get(brushes.len() / 2).map(|b| b.center) else {
                range.lifted = settled;
                return;
            };
            let face_size = self.map.face_size();
            let layering = &mut active.layering;
            let lays = layering.as_ref().is_some_and(|l| l.lays);
            match range.window {
                None => {
                    let window = range_window(center, &spec, face_size, lays);
                    let heights = WindowHeights::new(&self.map, window);
                    self.eroder.begin(Ground::Alone(heights));
                    if let Some(strata) = layering.as_mut().and_then(|l| l.strata.take()) {
                        self.eroder.begin_strata(strata);
                    }
                    range.window = Some(window);
                }
                Some(window) if near_side(&window, center, spec.radius) => {
                    let next = range_window(center, &spec, face_size, lays);
                    if next != window {
                        let heights = WindowHeights::new(&self.map, next);
                        self.eroder.move_to(Ground::Alone(heights));
                        range.window = Some(next);
                    }
                }
                Some(_) => {}
            }
            self.eroder.set_rain(self.world_rain);
            self.eroder
                .set_channel(self.brush.channel_shape(self.world_km));
            let mut erosion = self.brush.erosion.clamp(0.0, 1.0);
            let mut branching = 0.0;
            if lays {
                (erosion, branching) = (BELT_ERODE_GAIN * erosion, BELT_BRANCHING);
            }
            self.eroder.set_branching(self.world_seed, branching);
            let line = Arc::new(line.clone());
            if layering.is_some() {
                let rise = Rise::Range(Arc::clone(&line), u.clone());
                self.eroder.raise(rise);
            }
            let lift = Lift::Range(line, u);
            self.eroder.request(Vec::new(), erosion, lift, spec.limits);
            range.lifted = settled;
            return;
        }
        if all {
            for step in range.held.drain(..) {
                let stroke = active.id;
                self.link.push(tag, Op::Erode { stroke, step });
            }
            range.done = true;
        }
    }

    /// Asks for the band of the stroke, and sends the texels of the builds
    /// that arrived to the GPU. When the worker is idle and the area
    /// changed, asks for the relief of the area, at most each `AREA_GAP`.
    /// After the pen goes up, asks for the last area when its band holds
    /// each point. It does not wait for a build that is out. After a change of the settings, asks for a build of the
    /// whole area.
    pub(super) fn mountains(&mut self, now: Instant) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(mountains) = active.mountains.as_mut().filter(|r| !r.done) else {
            return;
        };
        mountains.paint.outline(self.mountaineer.sync());
        while let Some(texels) = self.mountaineer.poll() {
            let count = texels.iter().map(|(_, _, data)| data.len() as u64).sum();
            self.stats.stamps(active.id, 1, count);
            for (face, rect, data) in texels {
                active.touched[face] = Some(union(active.touched[face], rect));
                let face = face as u32;
                self.link.push(tag, Op::Upload { face, rect, data });
            }
            // A tilt that leaves the ground as it is shows its rock.
            let rock_only = match self.mountaineer.relief() {
                Some(Relief::Tilt(tilt)) => {
                    let area = tilt.area();
                    tilt.rock().is_some() && area.height_m <= 0.0 && area.erosion <= 0.0
                }
                _ => false,
            };
            if rock_only && !mountains.rock_only {
                self.preview.rock = true;
            }
            mountains.rock_only = rock_only;
        }
        let last_waits = active.ended && !mountains.last;
        if !self.mountaineer.idle() && !last_waits {
            return;
        }
        let (km, seed) = (self.world_km, self.world_seed);
        let paint = &mut mountains.paint;
        if mountains.rebuild {
            mountains.rebuild = false;
            mountains.last = true;
            if let Some(anchor) = paint.anchor.filter(|_| !paint.area.is_empty()) {
                let rings = area::ring_dirs(&paint.area);
                let mut area = mountains.area(&self.brush, rings, anchor, km, seed);
                if let ReliefArea::Mountains(work) = &mut area
                    && work.area.water.is_some()
                {
                    work.water = self.eroder.particle_gpu.get(self.mountaineer.sync());
                }
                self.mountaineer.request(Some(area), MountainStep::Fresh);
            }
            return;
        }
        if mountains.last {
            mountains.done = true;
            return;
        }
        let step = if active.ended {
            // The last build waits for the area of each point.
            if !paint.current() {
                return;
            }
            mountains.last = true;
            // A stroke with no points leaves the area as it is.
            if paint.points.is_empty() {
                return;
            }
            MountainStep::Last
        } else {
            let early = paint.built_at.is_some_and(|t| now - t < AREA_GAP);
            if !paint.changed() || early {
                return;
            }
            MountainStep::Part
        };
        paint.built(now);
        if mountains.last {
            mountains.history.push(paint.area.clone());
            mountains.redo.clear();
        }
        if paint.area.is_empty() {
            // An area with no paint left puts back the ground.
            self.mountaineer.request(None, step);
            return;
        }
        if !self.mountaineer.begun() {
            // The heightmap holds the ground from before the first stroke.
            let ground = tracing::info_span!("heightmap.snapshot").in_scope(|| self.map.snapshot());
            self.mountaineer.begin(ground);
        }
        let Some(anchor) = paint.anchor else {
            return;
        };
        let rings = area::ring_dirs(&paint.area);
        let mut area = mountains.area(&self.brush, rings, anchor, km, seed);
        if let ReliefArea::Tilt(tilt) = &mut area {
            tilt.area.draft = step == MountainStep::Part;
            if tilt.area.particles.is_some() {
                tilt.water = self.eroder.particle_gpu.get(self.mountaineer.sync());
            }
        }
        if let ReliefArea::Mountains(work) = &mut area
            && let Some(water) = &mut work.area.water
        {
            water.draft = step == MountainStep::Part;
            work.water = self.eroder.particle_gpu.get(self.mountaineer.sync());
        }
        self.mountaineer.request(Some(area), step);
    }

    /// After a held island is applied and its last build went to the GPU,
    /// asks the worker to erode it. Sends the texels of the erosion to the
    /// GPU when they arrive.
    pub(super) fn island_area(&mut self) {
        let tag = self.tag();
        let Some(active) = self.stroke.as_mut().filter(|a| a.ended && a.held.is_none()) else {
            return;
        };
        let Some(paint) =
            (active.mountains.as_mut()).filter(|p| p.mode == Mode::Island && p.done && !p.eroded)
        else {
            return;
        };
        if !paint.eroding {
            let settings = paint.settings.clone();
            let (Some(anchor), Some(settings)) = (paint.paint.anchor, settings) else {
                paint.eroded = true;
                return;
            };
            if paint.paint.area.is_empty() {
                paint.eroded = true;
                return;
            }
            let area = vale_terrain::IslandArea {
                rings: area::ring_dirs(&paint.paint.area),
                anchor,
                ..settings
            };
            let erosion = ChainErosion {
                amount: self.brush.erosion.clamp(0.0, 1.0),
                rain: self.world_rain,
                channel: self.brush.channel_shape(self.world_km),
                branching: (self.world_seed, self.brush.branching),
            };
            // The worker of the area holds the island of this area laid.
            let lent = self
                .mountaineer
                .lend()
                .filter(|l| matches!(&*l.relief, Relief::Island(island) if *island.area() == area));
            match lent {
                Some(lent) => self.islander.request_laid_island(lent, erosion),
                None => {
                    // The heightmap holds the ground from before the first
                    // stroke.
                    let map =
                        tracing::info_span!("heightmap.snapshot").in_scope(|| self.map.snapshot());
                    self.islander.request_island(map, area, erosion);
                }
            }
            paint.eroding = true;
        }
        while let Some((last, texels)) = self.islander.poll() {
            let count = texels.iter().map(|(_, _, data)| data.len() as u64).sum();
            self.stats.stamps(active.id, 1, count);
            for (face, rect, data) in texels {
                active.touched[face] = Some(union(active.touched[face], rect));
                let face = face as u32;
                self.link.push(tag, Op::Upload { face, rect, data });
            }
            if last {
                paint.eroded = true;
                return;
            }
        }
        if !self.islander.pending() {
            // A reset of the heightmap canceled the request.
            paint.eroded = true;
        }
    }

    /// After the last plan of a hotspot track or of an applied trench went
    /// to the GPU, asks the worker to erode the volcanoes. When the step
    /// arrives, sends it to the GPU.
    pub(super) fn volcanoes(&mut self) {
        let tag = self.tag();
        let Some(active) = self.stroke.as_mut().filter(|a| a.ended && a.held.is_none()) else {
            return;
        };
        let Some(ridge) = active.ridge.as_mut() else {
            return;
        };
        let ready = ridge.all_sent();
        let Some(erosion) = &mut ridge.volcanoes else {
            return;
        };
        if !ready || erosion.done {
            return;
        }
        if !erosion.asked {
            let n = self.map.face_size();
            // The heightmap holds the ground from before the stroke.
            let map = &self.map;
            let work = match &ridge.line {
                _ if erosion.amount <= 0.0 => None,
                BrushLine::Hotspot(line) if line.is_finished() => {
                    let windows = hotspot_windows(line, n);
                    let span = tracing::info_span!("window_heights", windows = windows.parts.len());
                    let parts = span.in_scope(|| {
                        (windows.parts.iter())
                            .map(|&part| WindowHeights::new(map, part))
                            .collect()
                    });
                    Some((
                        Ground::Islands(windows, parts),
                        Lift::Hotspot(Arc::new(line.clone())),
                        line.spec().limits,
                    ))
                }
                BrushLine::Trench(line) if line.spec().arc && !line.is_empty() => Some((
                    Ground::Alone(WindowHeights::new(map, trench_window(line, n))),
                    Lift::Trench(Arc::new(line.clone())),
                    line.spec().limits,
                )),
                _ => None,
            };
            let Some((ground, lift, limits)) = work else {
                erosion.done = true;
                return;
            };
            self.eroder.begin(ground);
            self.eroder.set_rain(self.world_rain);
            self.eroder
                .set_branching(self.world_seed, erosion.branching);
            self.eroder
                .set_channel(self.brush.channel_shape(self.world_km));
            self.eroder
                .request(Vec::new(), erosion.amount, lift, limits);
            erosion.asked = true;
        }
        let Some(step) = self.eroder.poll() else {
            if !self.eroder.pending() {
                // A reset of the heightmap canceled the request.
                erosion.done = true;
            }
            return;
        };
        if !step.is_empty() {
            for (touched, rect) in active.touched.iter_mut().zip(step.rects()) {
                if let Some(rect) = rect {
                    *touched = Some(union(*touched, rect));
                }
            }
            let stroke = active.id;
            self.link.push(tag, Op::Erode { stroke, step });
        }
        erosion.done = true;
    }

    /// After the last plan of a margin stroke went to the GPU, asks the
    /// worker to erode the margin of all its plans. When the step arrives,
    /// sends it to the GPU.
    pub(super) fn margin(&mut self) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(sea) = active.sea.as_mut() else {
            return;
        };
        let ready = active.ended && !sea.waiting() && sea.plans.is_empty();
        let Some(erosion) = sea.erosion.as_mut().filter(|e| ready && !e.done) else {
            return;
        };
        let amount = self.brush.erosion.clamp(0.0, 1.0);
        if !erosion.asked {
            if erosion.plans.is_empty() || amount <= 0.0 {
                erosion.done = true;
                return;
            }
            // The heightmap holds the ground from before the stroke.
            let plans = std::mem::take(&mut erosion.plans);
            let window = margin_window(&plans, self.map.face_size());
            let heights = WindowHeights::new(&self.map, window);
            self.eroder.begin(Ground::Alone(heights));
            self.eroder.set_rain(self.world_rain);
            self.eroder
                .set_branching(self.world_seed, self.brush.branching);
            self.eroder
                .set_channel(self.brush.channel_shape(self.world_km));
            let limits = self.brush.limits();
            let lift = Lift::Margin(Arc::new(plans));
            self.eroder.request(Vec::new(), amount, lift, limits);
            erosion.asked = true;
        }
        let Some(step) = self.eroder.poll() else {
            if !self.eroder.pending() {
                // A reset of the heightmap canceled the request.
                erosion.done = true;
            }
            return;
        };
        if !step.is_empty() {
            for (touched, rect) in active.touched.iter_mut().zip(step.rects()) {
                if let Some(rect) = rect {
                    *touched = Some(union(*touched, rect));
                }
            }
            let stroke = active.id;
            self.link.push(tag, Op::Erode { stroke, step });
        }
        erosion.done = true;
    }

    /// Asks for the band of a basin stroke while the pen paints. After a
    /// change of the basin, sends its line to the
    /// worker. When the basin arrives, sends its texels to the GPU.
    pub(super) fn basin(&mut self) {
        let tag = self.tag();
        let n = self.map.face_size();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(basin) = active.basin.as_mut() else {
            return;
        };
        if !active.ended && !basin.river {
            basin.paint.outline(self.mountaineer.sync());
        }
        if basin.stale {
            basin.stale = false;
            self.basiner.cancel();
            if basin.paint.area.is_empty() {
                // An area with no paint left puts back the ground.
                restore(&self.map, &self.link, tag, &mut active.touched);
                basin.done = true;
            } else {
                // The heightmap holds the ground from before the stroke.
                let map =
                    tracing::info_span!("heightmap.snapshot").in_scope(|| self.map.snapshot());
                let line = basin.line(n);
                let device = (line.spec().particles.is_some())
                    .then(|| self.eroder.particle_gpu.get(self.mountaineer.sync()))
                    .flatten();
                self.basiner.request(map, line, device);
                basin.done = false;
            }
        }
        if basin.done {
            return;
        }
        let Some(cut) = self.basiner.poll() else {
            return;
        };
        // The cut covers the ground from before the stroke, so the texels
        // of an earlier basin go back to that ground first.
        restore(&self.map, &self.link, tag, &mut active.touched);
        let texels = cut.rects.iter().map(|(_, _, data)| data.len() as u64).sum();
        self.stats.stamps(active.id, 1, texels);
        for (face, rect, data) in cut.rects {
            active.touched[face] = Some(union(active.touched[face], rect));
            let face = face as u32;
            self.link.push(tag, Op::Upload { face, rect, data });
        }
        basin.done = true;
    }

    /// The rock of the held area of the Mountains mode or the Tilt mode, after
    /// its last build.
    /// `None` in another mode, or if the layer has no rock layers.
    pub(super) fn held_rock(&self) -> Option<&RockMap> {
        let paint = self.stroke.as_ref()?.mountains.as_ref()?;
        match self.mountaineer.relief()? {
            Relief::Tilt(tilt) if paint.mode == Mode::Tilt => tilt.rock(),
            Relief::Mountains(m) if paint.mode == Mode::Mountains => m.rock(),
            _ => None,
        }
    }

    /// The rock after a folds stroke, a tilt, or mountains. The heightmap gets it at the
    /// end of the stroke.
    pub(super) fn stroke_rock(&self) -> Option<RockMap> {
        let folds = self.stroke.as_ref().and_then(|a| a.folds.as_ref());
        (folds.and_then(|f| f.rock.as_ref()))
            .or_else(|| self.held_rock())
            .cloned()
    }

    /// Asks the erosion worker for the rock after an uplift or a range stroke.
    /// The heightmap has the ground of the stroke. Returns `false` if the
    /// stroke does not raise the rock.
    pub(super) fn ask_rock(&mut self) -> bool {
        let Some(active) = &mut self.stroke else {
            return false;
        };
        let Some(layering) = &mut active.layering else {
            return false;
        };
        // The worker does not have the rock of a stroke with no erosion.
        if let Some(strata) = layering.strata.take() {
            self.eroder.cancel();
            self.eroder.begin_strata(strata);
            let line = active.ridge.as_ref().map(|ridge| &ridge.line);
            self.eroder.raise(match line {
                Some(BrushLine::Range(line)) => {
                    Rise::Range(Arc::new(line.clone()), 0.0..line.length())
                }
                _ => Rise::Stamps(std::mem::take(&mut layering.stamps)),
            });
        }
        self.eroder.request_rock(self.map.snapshot());
        true
    }

    /// Ends an uplift or a range stroke when its rock arrives.
    pub(super) fn take_rock(&mut self) {
        let active = self.stroke.as_ref();
        if !active.is_some_and(|a| a.layering.is_some() && a.reading == Some(0)) {
            return;
        }
        if let Some(rock) = self.eroder.poll_rock() {
            self.map.set_rock(Some(rock));
            self.end_read_stroke();
        }
    }

    /// Ends the stroke after the heightmap has its ground and its rock.
    pub(super) fn end_read_stroke(&mut self) {
        self.request_rivers();
        let _span = tracing::info_span!("heightmap.end_stroke").entered();
        self.edits += u64::from(self.map.end_stroke());
        self.stroke = None;
    }

    /// Sends the texels of the steps of a folds stroke to the GPU when they
    /// arrive. The rock of the last result waits for the end of the stroke.
    pub(super) fn folds(&mut self) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(folds) = active.folds.as_mut().filter(|f| !f.done) else {
            return;
        };
        while let Some(folded) = self.folder.poll() {
            let texels = match folded {
                Folded::Texels(texels) => texels,
                Folded::Last(rock) => {
                    (folds.rock, folds.done) = (rock, true);
                    return;
                }
            };
            let count = texels.iter().map(|(_, _, data)| data.len() as u64).sum();
            self.stats.stamps(active.id, 1, count);
            for (face, rect, data) in texels {
                active.touched[face] = Some(union(active.touched[face], rect));
                let face = face as u32;
                self.link.push(tag, Op::Upload { face, rect, data });
            }
        }
        if !self.folder.pending() {
            // A reset of the heightmap canceled the stroke.
            folds.done = true;
        }
    }

    /// While the pen of an island chain stroke draws, sends the line so far to
    /// the early worker, each time it is `EARLY_STEP` brush radii longer.
    /// After the pen goes up, sends the line to the worker. Sends the texels of the laid chain to the GPU when they
    /// arrive, and then the texels of its erosion.
    pub(super) fn island_chain(&mut self) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            self.islander.drop_early();
            return;
        };
        let Some(island) = active.island.as_mut().filter(|i| !i.done) else {
            return;
        };
        let erosion = ChainErosion {
            amount: island.amount,
            rain: self.world_rain,
            channel: self.brush.channel_shape(self.world_km),
            branching: (self.world_seed, island.branching),
        };
        if !active.ended {
            let length = island.line.length();
            if length - island.early > EARLY_STEP * island.line.spec().radius {
                if island.early == 0.0 {
                    // The heightmap holds the ground from before the stroke.
                    let map = &self.map;
                    self.islander.begin(|| map.snapshot(), erosion);
                }
                island.early = length;
                self.islander.early(&island.line);
            }
            return;
        }
        if !island.asked {
            if island.line.len() < 2 {
                island.done = true;
                return;
            }
            // The heightmap holds the ground from before the stroke.
            let map = tracing::info_span!("heightmap.snapshot").in_scope(|| self.map.snapshot());
            self.islander.request(map, island.line.clone(), erosion);
            island.asked = true;
        }
        // The laid chain shows at once, and its erosion follows.
        while let Some((last, texels)) = self.islander.poll() {
            let count = texels.iter().map(|(_, _, data)| data.len() as u64).sum();
            self.stats.stamps(active.id, 1, count);
            for (face, rect, data) in texels {
                active.touched[face] = Some(union(active.touched[face], rect));
                let face = face as u32;
                self.link.push(tag, Op::Upload { face, rect, data });
            }
            island.laid = true;
            if last {
                island.done = true;
                return;
            }
        }
        if !self.islander.pending() {
            // A reset of the heightmap canceled the request.
            island.done = true;
        }
    }
}
