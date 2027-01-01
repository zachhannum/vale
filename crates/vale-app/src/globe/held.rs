//! The erode, the uplift, and the held strokes of the globe.

use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;
use std::time::Instant;

use vale_globe::gpu::Op;
use vale_terrain::{
    ErodeBrush, LevelsGround, Mode, ParticleBrush, RidgeLine, RisingSpec, RisingStroke, Stamp,
    TexelRect, TrenchLine, WindowHeights,
};

use super::draw::union;
use super::erode::{
    Ground, Lift, Rise, Rising, erode_window, leaves_window, near_side, particle_window,
    stroke_window,
};
use super::island::Relief;
use super::{
    Basining, BrushLine, ERODE_PART_SECONDS, ERODE_PARTS, ERODE_RATE, ERODE_SECONDS,
    ERODE_SYNC_SECONDS, Finish, Globe, HOLD_SETTLE, Held, HeldSpec, IMPORT_TEXELS_PER_FRAME,
    PARTICLE_REQUEST_CELLS, PARTICLE_STEP_MYR, Playing, Ridging, Tool, UPLIFT_ERODE_RATE,
    UPLIFT_WEATHER_EVERY, restore,
};

/// Takes the next rows of `rects` for the upload of one frame.
fn next_rows(rects: &mut Vec<(usize, TexelRect)>) -> Option<(usize, TexelRect)> {
    let (face, rect) = rects.last_mut()?;
    let rows = (IMPORT_TEXELS_PER_FRAME / (rect.x1 - rect.x0).max(1)).max(1);
    let end = (rect.y0 + rows).min(rect.y1);
    let part = (*face, TexelRect { y1: end, ..*rect });
    rect.y0 = end;
    if rect.y0 >= rect.y1 {
        rects.pop();
    }
    Some(part)
}

impl Globe {
    /// Sends the erode step that arrived to the GPU. Then asks for the next
    /// step, with the places of the pen after the last one. A pen that holds
    /// still makes a step at its place. One step is in work at a time.
    ///
    /// The first request sets the cells of the stroke. If the stroke has the
    /// window of the brush, that window follows the pen. After the last step
    /// of the stroke, a fine pass cuts the small valleys.
    pub(super) fn erode(&mut self, now: Instant) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(erode) = &mut active.erode else {
            return;
        };
        let stroke = active.id;
        // The bends of the rivers grow with the number of steps, so each step
        // with particles stands for the same time. A slow worker gets the
        // steps later.
        let particles = self.brush.erode_particles;
        let counts = particles && !self.rivers.sync();
        if counts {
            erode.count(now, self.brush.strength_m, active.ended);
        }
        if let Some(step) = self.eroder.poll().filter(|step| !step.is_empty()) {
            for (touched, rect) in active.touched.iter_mut().zip(step.rects()) {
                if let Some(rect) = rect {
                    *touched = Some(union(*touched, rect));
                }
            }
            // The rest of the step before goes in this frame, and the new
            // step starts in the next one. Thus a frame has one step.
            let rest = erode.playing.take();
            let rest = rest.and_then(|mut playing| playing.take(now, true));
            let parts = (erode.seconds / ERODE_PART_SECONDS).round() as usize;
            let whole = erode.refined || self.rivers.sync();
            erode.playing = Some(Playing {
                step,
                start: now,
                sent: 0,
                count: if whole {
                    1
                } else {
                    parts.clamp(1, ERODE_PARTS)
                },
            });
            if let Some(step) = rest {
                self.link.push(tag, Op::Erode { stroke, step });
                return;
            }
        }
        if let Some(playing) = &mut erode.playing {
            if let Some(step) = playing.take(now, false) {
                self.link.push(tag, Op::Erode { stroke, step });
            }
            if playing.sent == playing.count {
                erode.playing = None;
            }
        }
        if self.eroder.pending() {
            return;
        }
        if counts {
            if erode.owed < 1.0 && !active.ended {
                return;
            }
        } else {
            erode.owed = if active.ended { 0.0 } else { 1.0 };
        }
        let mut brushes = std::mem::take(&mut erode.brushes);
        if brushes.is_empty() && (!active.ended || (particles && erode.owed >= 1.0)) {
            brushes.extend(erode.held);
        }
        if brushes.is_empty() {
            if active.ended && erode.begun && !erode.refined {
                erode.refined = true;
                self.eroder.request_fine(self.brush.limits());
            }
            return;
        }
        let seconds = match erode.stepped {
            Some(last) if !self.rivers.sync() => {
                let seconds = now.saturating_duration_since(last).as_secs_f64();
                seconds.clamp(*ERODE_SECONDS.start(), *ERODE_SECONDS.end())
            }
            _ => ERODE_SYNC_SECONDS,
        };
        erode.stepped = Some(now);
        erode.seconds = seconds;
        let (first, last) = (brushes[0], brushes[brushes.len() - 1]);
        let face_size = self.map.face_size();
        let (begun, window, owed) = (erode.begun, erode.window, erode.owed);
        let mut next = window;
        if !begun {
            next = if particles {
                let (center, radius) = (first.center, first.radius);
                Some(particle_window(center, radius, face_size, self.world_km))
            } else {
                erode_window(self.chosen, first.center, first.radius, face_size)
            };
            let ground = self.erode_ground(next);
            self.eroder.begin_fine(ground, self.map.snapshot());
            self.eroder.set_rock(self.map.rock().cloned());
        } else if let Some(window) = window
            && (if particles { leaves_window } else { near_side })(
                &window,
                last.center,
                last.radius,
            )
        {
            let moved = if particles {
                particle_window(last.center, last.radius, face_size, self.world_km)
            } else {
                stroke_window(last.center, last.radius, face_size)
            };
            if moved != window {
                self.eroder.follow(moved);
                next = Some(moved);
            }
        }
        if let Some(erode) = self.stroke.as_mut().and_then(|a| a.erode.as_mut()) {
            (erode.begun, erode.window) = (true, next);
        }
        // One request has some of the steps, so the ground follows the pen.
        let side = next.map_or(1, |window| window.cells);
        let most = (PARTICLE_REQUEST_CELLS / (side * side)).max(1);
        let runs = (owed as usize).clamp(1, most);
        if let Some(erode) = self.stroke.as_mut().and_then(|a| a.erode.as_mut()) {
            erode.owed = (owed - runs as f64).max(0.0);
        }
        let rate = self.brush.strength_m * ERODE_RATE * seconds;
        self.eroder.set_rain(self.world_rain);
        self.eroder
            .set_branching(self.world_seed, self.brush.branching);
        self.eroder.set_deposition(self.brush.deposition);
        self.eroder.set_particles(particles.then(|| ParticleBrush {
            settings: self.brush.particle_settings(PARTICLE_STEP_MYR),
            world_km: self.world_km,
            runs,
        }));
        self.eroder
            .set_channel(self.brush.channel_shape(self.world_km));
        self.eroder
            .request(brushes, rate, Lift::None, self.brush.limits());
    }

    /// Sends the erode step of an uplift stroke that arrived to the GPU, and
    /// then weather stamps on the ground of that step. Then asks for the
    /// next step, with the stamps after the last one. One step is in work at
    /// a time.
    ///
    /// The rate of a step grows with the number of its stamps. Thus the
    /// erosion follows the uplift, and not the speed of the worker.
    pub(super) fn uplift(&mut self, now: Instant) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(uplift) = &mut active.uplift else {
            return;
        };
        if uplift.rising.is_some() {
            return self.uplift_with_particles();
        }
        let erosion = self.brush.erosion.clamp(0.0, 1.0);
        if let Some(step) = self.eroder.poll() {
            if !step.is_empty() {
                for (touched, rect) in active.touched.iter_mut().zip(step.rects()) {
                    if let Some(rect) = rect {
                        *touched = Some(union(*touched, rect));
                    }
                }
                let stroke = active.id;
                self.link.push(tag, Op::Erode { stroke, step });
            }
            let stamps = std::mem::take(&mut uplift.asked);
            for stamp in stamps.iter().step_by(UPLIFT_WEATHER_EVERY) {
                let stamp = Stamp {
                    mode: Mode::Weather,
                    flow: stamp.flow * erosion,
                    ..*stamp
                };
                self.backlog.push(self.map.stamp_plan(&stamp), now);
            }
        }
        if self.eroder.pending() || uplift.stamps.is_empty() {
            return;
        }
        let stamps = std::mem::take(&mut uplift.stamps);
        let layering = &mut active.layering;
        // The cells follow the size of the brush, and the window of the
        // cells follows the pen.
        let (first, last) = (stamps[0], stamps[stamps.len() - 1]);
        let face_size = self.map.face_size();
        match uplift.window {
            None => {
                let window = stroke_window(first.center, first.radius, face_size);
                let heights = WindowHeights::new(&self.map, window);
                self.eroder.begin(Ground::Alone(heights));
                if let Some(strata) = layering.as_mut().and_then(|l| l.strata.take()) {
                    self.eroder.begin_strata(strata);
                }
                uplift.window = Some(window);
            }
            Some(window) if near_side(&window, last.center, last.radius) => {
                let next = stroke_window(last.center, last.radius, face_size);
                if next != window {
                    let heights = WindowHeights::new(&self.map, next);
                    self.eroder.move_to(Ground::Alone(heights));
                    uplift.window = Some(next);
                }
            }
            Some(_) => {}
        }
        let brushes = stamps.iter().map(|stamp| ErodeBrush {
            center: stamp.center,
            radius: stamp.radius,
            hardness: stamp.hardness,
            flow: stamp.flow,
        });
        // A slope with no valley erodes less with smaller cells, so the
        // rate grows with the number of cells in the radius.
        let cells = uplift.window.map_or(1.0, |window| {
            let cell = FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
            first.radius / cell
        });
        let rate = erosion * UPLIFT_ERODE_RATE * (cells / 16.0).sqrt() * stamps.len() as f64;
        let limits = self.brush.limits();
        self.eroder.set_rain(self.world_rain);
        self.eroder
            .set_branching(self.world_seed, self.brush.branching);
        self.eroder.set_deposition(self.brush.deposition);
        self.eroder
            .set_channel(self.brush.channel_shape(self.world_km));
        if layering.is_some() {
            self.eroder.raise(Rise::Stamps(stamps.clone()));
        }
        let lift = Lift::Raise(Box::new(stamps[0]));
        self.eroder.request(brushes.collect(), rate, lift, limits);
        uplift.asked = stamps;
    }

    /// The uplift of a stroke with particles. The worker gets the stamps, and
    /// only the stamps set its groups. Its steps go to the GPU when they
    /// arrive. After the last one, the ground of the worker goes to the GPU,
    /// some rows in each frame.
    fn uplift_with_particles(&mut self) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(uplift) = &mut active.uplift else {
            return;
        };
        let Some(rising) = &mut uplift.rising else {
            return;
        };
        while let Some(step) = self.eroder.poll() {
            if step.is_empty() {
                continue;
            }
            for (touched, rect) in active.touched.iter_mut().zip(step.rects()) {
                if let Some(rect) = rect {
                    *touched = Some(union(*touched, rect));
                }
            }
            let stroke = active.id;
            self.link.push(tag, Op::Erode { stroke, step });
        }
        if self.eroder.pending() || rising.done {
            return;
        }
        if rising.all_asked {
            // The ground covers the stamps of the preview, so it goes after
            // them.
            if !self.backlog.is_empty() {
                return;
            }
            if let Some(ground) = self.eroder.take_ground() {
                let rects = active.touched.iter().enumerate();
                let rects = rects.filter_map(|(face, rect)| Some((face, (*rect)?)));
                rising.ground = Some((ground, rects.collect()));
            }
            rising.done = rising.ground.as_mut().is_none_or(|(ground, rects)| {
                if let Some((face, rect)) = next_rows(rects) {
                    let mut data = Vec::new();
                    ground.read_rect(face, rect, &mut data);
                    let face = face as u32;
                    self.link.push(tag, Op::Upload { face, rect, data });
                }
                rects.is_empty()
            });
            if rising.done {
                rising.ground = None;
            }
            return;
        }
        if uplift.stamps.is_empty() && !active.ended {
            return;
        }
        if uplift.stamps.is_empty() && !rising.begun {
            rising.done = true;
            return;
        }
        if !rising.begun {
            rising.begun = true;
            let spec = RisingSpec {
                settings: self.brush.particle_settings(PARTICLE_STEP_MYR),
                erosion: self.brush.erosion.clamp(0.0, 1.0),
                branching: (self.world_seed, self.brush.branching),
                limits: self.brush.limits(),
                world_km: self.world_km,
            };
            self.eroder
                .begin_rising(RisingStroke::new(self.map.snapshot(), spec));
            if let Some(strata) = active.layering.as_mut().and_then(|l| l.strata.take()) {
                self.eroder.begin_strata(strata);
            }
        }
        rising.all_asked = active.ended;
        let stamps = std::mem::take(&mut uplift.stamps);
        self.eroder
            .request_rising(Rising::Stamps(stamps, active.ended));
    }

    /// Ends the held stroke when another tool, another mode, another layer,
    /// a stroke test, or an import needs the heightmap. Else makes the held
    /// stroke follow the settings of the brush, after they hold still for
    /// `HOLD_SETTLE`. A new change restarts an ocean ridge, after the GPU
    /// did the work before it. A basin follows after its last basin
    /// arrived. After `apply_held`, the stroke ends when its texels follow
    /// the settings.
    pub(super) fn hold(&mut self, now: Instant, in_flight: bool) {
        let Some(mode) = self.holding() else {
            return;
        };
        let other = self.tool != Tool::Brush || self.brush.mode != mode;
        if other || self.pending.is_some() || self.test_wanted.is_some() || self.import.is_some() {
            if let Some(active) = &mut self.stroke {
                active.held = None;
            }
            return;
        }
        let (km, seed, n) = (self.world_km, self.world_seed, self.map.face_size());
        let globe_radius = self.radius();
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(held) = &mut active.held else {
            return;
        };
        // A line that changes no texel holds nothing. A basin stays held with
        // no area. An area of the Levels mode stays held with a curve that
        // changes nothing, because its graph shows the ground of the area. The erosion of a held trench waits until the stroke is
        // applied.
        let sent = active.ridge.as_ref().is_none_or(Ridging::all_sent);
        let done = active.basin.as_ref().is_none_or(Basining::idle)
            && active.mountains.as_ref().is_none_or(|r| r.done);
        let empty = active.touched.iter().all(Option::is_none);
        let levels = active.mountains.as_ref().is_some_and(|paint| {
            paint.mode == Mode::Levels && (!paint.paint.area.is_empty() || !paint.redo.is_empty())
        });
        if sent && done && active.basin.is_none() && !levels && empty {
            active.held = None;
            return;
        }
        let size = (self.brush.size_points, self.brush.lock);
        if size != held.size {
            held.size = size;
            held.radius = self.brush.radius(globe_radius);
        }
        let spec = match held.spec {
            HeldSpec::Mountains(..) => HeldSpec::mountains(&self.brush, km, seed),
            HeldSpec::Island(..) => HeldSpec::area(Mode::Island, &self.brush, km, seed),
            HeldSpec::Levels(..) => HeldSpec::area(Mode::Levels, &self.brush, km, seed),
            HeldSpec::Tilt(..) => HeldSpec::area(Mode::Tilt, &self.brush, km, seed),
            HeldSpec::Ridge(_) => HeldSpec::Ridge(self.brush.ridge_spec(held.radius, km, seed)),
            HeldSpec::Basin(_) => HeldSpec::Basin(self.brush.basin_spec(km, seed, self.world_rain)),
            HeldSpec::Trench(_) => HeldSpec::Trench(self.brush.trench_spec(km, seed)),
        };
        let wanted = (spec, self.brush.flow);
        if wanted != held.wanted {
            (held.wanted, held.changed) = (wanted, now);
        }
        if wanted == (held.spec, held.flow) {
            if held.apply && sent && done {
                active.held = None;
            }
            return;
        }
        let settled = now.saturating_duration_since(held.changed) >= HOLD_SETTLE;
        if !held.apply && !settled {
            return;
        }
        // A Mountains, Island, Levels, or Tilt area builds again with the new
        // settings.
        if let (
            HeldSpec::Mountains(..)
            | HeldSpec::Island(..)
            | HeldSpec::Levels(..)
            | HeldSpec::Tilt(..),
            Some(paint),
        ) = (spec, &mut active.mountains)
        {
            if paint.done {
                (held.spec, held.flow) = wanted;
                (paint.rebuild, paint.done) = (true, false);
            }
            return;
        }
        match (spec, &mut active.ridge, &mut active.basin) {
            (HeldSpec::Ridge(_) | HeldSpec::Trench(_), Some(ridge), _) => {
                if in_flight {
                    return;
                }
                let smaller = match (spec.radius(), held.spec.radius()) {
                    (Some(new), Some(old)) => new < old,
                    _ => false,
                };
                (held.spec, held.flow) = wanted;
                let scale = held.flow / held.drawn_flow.max(1e-6);
                let points = ridge.points.iter();
                let points = points.map(|&(dir, flow)| (dir, (flow * scale).min(1.0)));
                ridge.line = match (spec, &ridge.line) {
                    (HeldSpec::Ridge(spec), BrushLine::Ridge(old)) => {
                        let mut line = RidgeLine::new(spec, n, self.brush.elevation);
                        points.for_each(|(dir, flow)| line.push(dir, flow));
                        for guide in old.guide_strokes() {
                            line.add_guide(guide);
                        }
                        BrushLine::Ridge(line)
                    }
                    (HeldSpec::Trench(spec), BrushLine::Trench(_)) => {
                        let mut line = TrenchLine::new(spec, n, self.brush.elevation);
                        points.for_each(|(dir, flow)| line.push(dir, flow));
                        BrushLine::Trench(line)
                    }
                    _ => return,
                };
                ridge.resend();
                // Each part of a plan writes the ground from before the
                // stroke and then the ridge into its rectangle. With the
                // same line, the parts of a radius that is not smaller
                // cover each texel in the reach of the old line. Thus the
                // old ridge shows until the new one covers it. A smaller ridge needs the ground back
                // first.
                if smaller {
                    restore(&self.map, &self.link, tag, &mut active.touched);
                }
            }
            (HeldSpec::Basin(spec), _, Some(basin)) => {
                if !done || self.basiner.pending() {
                    return;
                }
                (held.spec, held.flow) = wanted;
                basin.spec = spec;
                basin.stale = true;
            }
            _ => {}
        }
    }

    /// True if a stroke is held, its texels follow the settings, and no
    /// work of it waits on the CPU. Its last work can still be on the GPU.
    pub fn held_idle(&self) -> bool {
        let Some(active) = self.stroke.as_ref().filter(|a| a.ended) else {
            return false;
        };
        let Some(held) = &active.held else {
            return false;
        };
        let sent = active.ridge.as_ref().is_none_or(Ridging::all_sent);
        let done = active.basin.as_ref().is_none_or(Basining::idle)
            && active.mountains.as_ref().is_none_or(|r| r.done);
        let current = held.wanted == (held.spec, held.flow);
        current && sent && done && self.inputs.is_empty() && self.backlog.is_empty()
    }

    /// True while the held stroke follows a change of the settings.
    pub fn held_updating(&self) -> bool {
        self.holding().is_some() && !self.held_idle()
    }

    /// The work of the stroke after the pen goes up or the held stroke is
    /// applied, if it takes longer than `finish_show`.
    pub fn finishing(&self) -> Option<Finish> {
        let active = self
            .stroke
            .as_ref()
            .filter(|a| a.ended && a.held.is_none())?;
        if active.finishing?.elapsed() < self.finish_show {
            return None;
        }
        if let Some(ridge) = active.ridge.as_ref().filter(|r| !r.all_sent()) {
            let share = ridge.sent as f32 / ridge.line.len().max(1) as f32;
            return Some(Finish::Drawing(share));
        }
        // The worker lays the island chain before it erodes it.
        if let Some(island) = active.island.as_ref().filter(|i| !i.done && !i.laid) {
            let share = if island.asked {
                self.islander.laid_share()
            } else {
                0.0
            };
            return Some(Finish::Drawing(share));
        }
        if self.eroder.pending() || self.islander.pending() || self.folder.pending() {
            return Some(Finish::Eroding);
        }
        Some(Finish::Finishing)
    }

    /// The highest elevation of a held mountains area, in meters, or `None`
    /// before its first result.
    pub fn held_peak_m(&self) -> Option<f64> {
        (self.holding() == Some(Mode::Mountains))
            .then(|| self.mountaineer.peak())?
            .map(|level| self.range.meters(level))
    }

    /// The ground of the painted area of the Levels mode, or `None` before its
    /// first result.
    pub fn levels_ground(&self) -> Option<Arc<LevelsGround>> {
        let paint = self.stroke.as_ref()?.mountains.as_ref()?;
        match self.mountaineer.relief()? {
            Relief::Levels(levels) if paint.mode == Mode::Levels => levels.ground().cloned(),
            _ => None,
        }
    }

    /// The mode of the held stroke. After the pen goes up, an ocean ridge, a
    /// trench, or a basin shows and follows the settings, and the heightmap
    /// waits for `apply_held`.
    pub fn holding(&self) -> Option<Mode> {
        let active = self.stroke.as_ref().filter(|a| a.ended)?;
        Some(active.held.as_ref()?.mode)
    }

    /// Ends the held stroke after its texels follow the settings. The
    /// heightmap gets its texels, as one undo step.
    pub fn apply_held(&mut self) {
        let active = self.stroke.as_mut().filter(|a| a.ended);
        if let Some(held) = active.and_then(|a| a.held.as_mut()) {
            held.apply = true;
        }
    }

    /// The number of rivers of the held basin.
    pub fn basin_rivers(&self) -> usize {
        let basin = self.stroke.as_ref().and_then(|a| a.basin.as_ref());
        basin.map_or(0, Basining::river_count)
    }

    /// Ends the held stroke with no change. The GPU gets the ground from
    /// before the stroke again.
    pub fn discard_held(&mut self) {
        if self.holding().is_none() {
            return;
        }
        let tag = self.tag();
        if let Some(active) = &mut self.stroke {
            self.basiner.cancel();
            self.islander.cancel();
            self.mountaineer.cancel();
            restore(&self.map, &self.link, tag, &mut active.touched);
        }
        self.map.end_stroke();
        self.stroke = None;
    }

    /// True while the work of the stroke after the pen goes up can stop with
    /// no change: an island chain that the worker lays or erodes, or a
    /// belt of folds.
    pub fn can_cancel_finish(&self) -> bool {
        let active = self.stroke.as_ref().filter(|a| a.ended && a.held.is_none());
        let island = active.and_then(|a| a.mountains.as_ref());
        let island = island.is_some_and(|p| p.mode == Mode::Island && p.working());
        island
            || active
                .and_then(|a| a.island.as_ref())
                .is_some_and(|i| !i.done)
            || active
                .and_then(|a| a.folds.as_ref())
                .is_some_and(|f| !f.done)
    }

    /// Stops the work of the stroke after the pen goes up, if
    /// `can_cancel_finish`. The GPU gets the ground from before the stroke
    /// again, or an island of the Island mode is held again. The heightmap,
    /// the undo steps, and the project do not change.
    pub fn cancel_finish(&mut self) {
        if !self.can_cancel_finish() {
            return;
        }
        // An applied island stops its erosion and is held again, while the
        // brush is in the Island mode.
        let island = self.tool == Tool::Brush && self.brush.mode == Mode::Island;
        if let Some(active) = self.stroke.as_mut().filter(|_| island)
            && let Some(paint) = active.mountains.as_mut().filter(|p| p.mode == Mode::Island)
        {
            self.islander.cancel();
            let (km, seed) = (self.world_km, self.world_seed);
            let spec = match &paint.settings {
                Some(area) => HeldSpec::island(area),
                None => HeldSpec::area(Mode::Island, &self.brush, km, seed),
            };
            (paint.eroding, paint.eroded) = (false, false);
            active.finishing = None;
            active.held = Some(Held {
                mode: Mode::Island,
                size: (self.brush.size_points, self.brush.lock),
                radius: paint.paint.radius,
                drawn_flow: self.brush.flow,
                flow: self.brush.flow,
                spec,
                wanted: (spec, self.brush.flow),
                changed: Instant::now(),
                apply: false,
            });
            return;
        }
        let tag = self.tag();
        if let Some(active) = &mut self.stroke {
            self.islander.cancel();
            self.mountaineer.cancel();
            self.folder.cancel();
            restore(&self.map, &self.link, tag, &mut active.touched);
        }
        // The heightmap gets the texels of the stroke only after its work, so it holds the ground from before the stroke.
        self.map.cancel_stroke();
        self.stroke = None;
    }
}
