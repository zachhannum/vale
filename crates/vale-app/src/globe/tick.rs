//! The step of the globe in each frame, with its events, its tests, and its inputs.

use std::time::Instant;

use vale_globe::compile;
use vale_globe::gpu::{Changes, Event, Op};
use vale_globe::math::V3;
use vale_store::Uuid;
use vale_terrain::{FACES, Mode, ROCK_LIFT_KM, Strata};

use super::brush::{Sample, Stroke, set_world};
use super::{
    Active, Basining, BrushLine, Eroding, FRACTURE_REACH, Folding, Globe, Held, HeldSpec, Input,
    Islanding, Layering, Mountaining, Ridging, RisingUplift, SeaStroke, Tool, Uplifting, brush,
    builds_area, line_of,
};

/// A random seed for the new rock layers of a stroke.
fn rock_seed() -> u64 {
    Uuid::new_v4().as_u128() as u64
}

impl Globe {
    /// Runs the brush for one frame. `now` is the start of the frame. Returns
    /// `true` if the brush needs one more frame.
    #[tracing::instrument(name = "globe.advance", skip_all)]
    pub fn advance(&mut self, now: Instant) -> bool {
        let zooming = self.run_zoom_test(now);
        self.details.idle_frame();
        if self.format.is_none() {
            self.sync_maps();
            self.inputs.clear();
            self.pump_import(false);
            self.pump_export(false);
            return zooming || self.import.is_some() || self.export.is_some();
        }
        if self.link.gpu_failed() {
            self.stop_after_gpu_failure();
            return false;
        }
        // The count comes first. A result that arrives after this line makes
        // one more frame.
        let in_flight = self.link.busy.any();
        self.switch_if_idle();
        self.check_budget();
        // An import starts in the frame after the end of a stroke, so that
        // the stroke and the import are two edits.
        self.pump_import(false);
        self.pump_export(false);
        self.read_events();
        // An undo or a redo goes to the GPU before the stamps of the next
        // stroke.
        self.queue_changes();
        self.run_test(now, in_flight);
        self.read_inputs();
        self.erode(now);
        self.uplift(now);
        self.hold(now, in_flight);
        self.ridge(now, in_flight);
        self.range();
        self.mountains(now);
        self.volcanoes();
        self.margin();
        self.basin();
        self.island_chain();
        self.folds();
        self.take_rock();
        self.island_area();
        self.send_stamps(now, in_flight);
        if let Some(active) = &mut self.stroke
            && active.ended
            && active.held.is_none()
        {
            active.finishing.get_or_insert(now);
        }
        // A held stroke with no work in progress needs no frames.
        let busy = (self.busy() && !self.held_idle()) || self.loading() || self.details_loading();
        let compiling = compile::compiling();
        let edges = self.link.take_edges_pending();
        zooming
            || in_flight
            || busy
            || compiling
            || edges
            || self.rivers.pending()
            || self.export.is_some()
    }

    /// After a failure, the GPU heightmap and its readbacks are not valid,
    /// so the open stroke ends with no change and the brush stops. The CPU
    /// heightmap keeps the strokes before the failure.
    fn stop_after_gpu_failure(&mut self) {
        if !self.gpu_failed {
            self.gpu_failed = true;
            tracing::error!(
                stroke = self.stroke.as_ref().map(|a| a.id),
                "the GPU failed: the open stroke is cancelled, and the brush stops"
            );
            crate::log_file::write("gpu: a command buffer failed, and the brush stops");
            self.stroke = None;
            self.folder.cancel();
            self.eroder.cancel();
            self.map.cancel_stroke();
        }
        self.inputs.clear();
    }

    /// Makes the next command buffer with a readback act as if it failed on
    /// the GPU.
    pub fn fail_gpu_for_test(&self) {
        self.link.fail_gpu_for_test();
    }

    #[tracing::instrument(name = "globe.read_events", skip_all)]
    fn read_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Done {
                    stroke,
                    sample,
                    done,
                } => self.stats.delay(stroke, sample, done),
                Event::Passes { stroke, passes } => self.stats.passes(stroke, passes),
                Event::Texels {
                    stroke,
                    face,
                    rect,
                    data,
                } => {
                    let Some(active) = self.stroke.as_mut().filter(|a| a.id == stroke) else {
                        continue;
                    };
                    let _span = tracing::info_span!(
                        "globe.texels",
                        face,
                        width = rect.x1 - rect.x0,
                        height = rect.y1 - rect.y0
                    )
                    .entered();
                    // Only the tiles that the stroke changed go to the
                    // rivers, the reduced heightmap, and the reduced copy
                    // of the layer.
                    let face = face as usize;
                    let changed = tracing::info_span!("heightmap.store_rect")
                        .in_scope(|| self.map.store_rect_changed(face, rect, &data));
                    tracing::info_span!("rivers.update", tiles = changed.len()).in_scope(|| {
                        for &rect in &changed {
                            self.rivers.update(&self.map, face, rect);
                        }
                    });
                    let budget = self.uploads.budget;
                    let stored = Changes {
                        reset: false,
                        rects: changed.into_iter().map(|rect| (face, rect)).collect(),
                    };
                    let layer = self.layers.iter_mut().find(|l| Some(l.id) == self.raster);
                    if let Some(layer) = layer {
                        let _span = tracing::info_span!("layer.changed").entered();
                        layer.changed(Some(&self.map), &stored, budget);
                    }
                    let left = active.reading.get_or_insert(1);
                    *left -= 1;
                    if *left == 0 {
                        // The fill marks its tiles as changed, so the next
                        // frame sends them to the GPU and the rivers.
                        if active.fills_holes {
                            let _span = tracing::info_span!("heightmap.fill_coast_holes").entered();
                            self.map.fill_coast_holes();
                        }
                        if let Some(rock) = self.stroke_rock() {
                            self.map.set_rock(Some(rock));
                        }
                        // The rock of an uplift or a range stroke comes from
                        // its worker.
                        if !self.ask_rock() {
                            self.end_read_stroke();
                        }
                    }
                }
            }
        }
    }

    fn run_test(&mut self, now: Instant, in_flight: bool) {
        let Some(mut test) = self.test.take() else {
            return;
        };
        // A held stroke of the test is applied after its pen up.
        if test.waiting() {
            let active = self.stroke.as_mut().filter(|a| a.ended);
            if let Some(held) = active.and_then(|a| a.held.as_mut()) {
                held.apply = true;
            }
        }
        let idle = self.stroke.is_none() && self.inputs.is_empty();
        // The compiles are not a part of the times of the strokes.
        if test.count_done() == 0 && !test.drawing() && self.wait_for_brushes(test.modes()) {
            self.test = Some(test);
            return;
        }
        if !test.drawing() && idle {
            test.finish(now);
            match test.next() {
                Some(part) => {
                    self.brush = test.brush(part);
                    self.inputs.push_back(Input::Down);
                    test.begin(now, part);
                }
                // The last delay must arrive before the report.
                None if in_flight => {}
                None => {
                    self.brush = test.saved;
                    let mut report = self.stats.report(test.count());
                    report.push_str(&test.times_report());
                    self.test_report = Some(report);
                    return;
                }
            }
        }
        let radius = (test.radius()).unwrap_or_else(|| self.brush.radius(self.radius()));
        for dir in test.due(now) {
            let sample = Sample {
                dir: Some(dir),
                flow: brush::FIXED_FLOW,
                radius,
            };
            self.inputs.push_back(Input::Sample(sample, now));
        }
        if test.end_if_complete(now) {
            self.inputs.push_back(Input::Up);
        }
        self.test = Some(test);
    }

    #[tracing::instrument(name = "globe.read_inputs", skip_all)]
    fn read_inputs(&mut self) {
        while let Some(&input) = self.inputs.front() {
            let outline_seed = self.outline_seed();
            match input {
                Input::Down => {
                    // A new stroke on a held basin changes its area or draws
                    // a river, in the same undo step. It does not wait for
                    // the worker.
                    if self.tool == Tool::Brush && self.brush.mode == Mode::Basin {
                        let active = self.stroke.as_mut().filter(|a| a.ended);
                        let held = active.filter(|a| a.held.as_ref().is_some_and(|h| !h.apply));
                        if let Some(active) = held
                            && let Some(basin) = &mut active.basin
                        {
                            basin.next_stroke(self.brush.area_paint);
                            active.stroke = Stroke::default();
                            active.sampled = None;
                            active.ended = false;
                            active.finishing = None;
                            self.inputs.pop_front();
                            continue;
                        }
                    }
                    // A new stroke on a held Mountains area or island changes
                    // the area, in the same undo step. It does not wait for
                    // the worker: the build that waits goes first, and the
                    // builds of the new stroke follow it.
                    if self.tool == Tool::Brush && builds_area(self.brush.mode) {
                        let active = self.stroke.as_mut().filter(|a| a.ended);
                        let held = active.filter(|a| a.held.as_ref().is_some_and(|h| !h.apply));
                        if let Some(active) = held
                            && let (Some(held), Some(paint)) =
                                (&mut active.held, &mut active.mountains)
                        {
                            // A change of the settings that waits to hold
                            // still builds the area now.
                            if held.wanted != (held.spec, held.flow) {
                                (held.spec, held.flow) = held.wanted;
                                paint.rebuild = true;
                            }
                            let map = &self.map;
                            paint.flush(
                                &mut self.mountaineer,
                                &self.brush,
                                (self.world_km, self.world_seed),
                                || map.snapshot(),
                                Instant::now(),
                            );
                            paint.next_stroke(self.brush.area_subtract());
                            active.stroke = Stroke::default();
                            active.sampled = None;
                            active.ended = false;
                            active.finishing = None;
                            self.inputs.pop_front();
                            continue;
                        }
                    }
                    // A new stroke that starts near the line of a held ocean
                    // ridge draws a fracture zone of it, in the same undo
                    // step.
                    if self.tool == Tool::Brush && self.brush.mode == Mode::OceanRidge {
                        let active = self.stroke.as_mut().filter(|a| a.ended);
                        let held = active.filter(|a| a.held.as_ref().is_some_and(|h| !h.apply));
                        if let Some(active) = held
                            && let (Some(held), Some(ridge)) = (&active.held, &mut active.ridge)
                        {
                            // The first place of the pen decides.
                            let first = match self.inputs.get(1) {
                                None => break,
                                Some(Input::Sample(sample, _)) => sample.dir,
                                Some(_) => None,
                            };
                            let reach = FRACTURE_REACH * held.radius;
                            if first.is_some_and(|p| ridge.distance(p) <= reach) {
                                ridge.guide = Some(Vec::new());
                                active.stroke = Stroke::default();
                                active.sampled = None;
                                active.ended = false;
                                self.inputs.pop_front();
                                continue;
                            }
                        }
                    }
                    if let Some(active) = &mut self.stroke {
                        // The stroke before this one still waits for its
                        // texels. A new stroke applies a held one.
                        active.ended = true;
                        active.held = None;
                        break;
                    }
                    // A strip that waits has texels from before the stroke.
                    // It must reach the GPU before the first stamp.
                    if self.uploading() {
                        break;
                    }
                    // The import has the undo entry of the heightmap.
                    if self.import.as_ref().is_some_and(|job| job.started) {
                        break;
                    }
                    self.strokes += 1;
                    // `queued` counts the inputs that wait behind this one.
                    tracing::info!(
                        mode = ?self.brush.mode,
                        tool = ?self.tool,
                        queued = self.inputs.len() - 1,
                        floor = ?self.brush.floor_on.then_some(self.brush.floor_m),
                        ceiling = ?self.brush.ceiling_on.then_some(self.brush.ceiling_m),
                        "stroke.begin"
                    );
                    // The mode can change before a held stroke ends.
                    let rule = self.brush.mode.rock_rule();
                    self.map
                        .begin_stroke_with(rule, rock_seed(), ROCK_LIFT_KM / self.world_km);
                    if matches!(
                        self.brush.mode,
                        Mode::Paint
                            | Mode::Coastline
                            | Mode::Seamounts
                            | Mode::AbyssalHills
                            | Mode::Margin
                            | Mode::Plateau
                            | Mode::Scarp
                            | Mode::Land
                            | Mode::Trench
                    ) {
                        // The stamps of the last stroke are in the queue
                        // before this change.
                        let tag = self.tag();
                        self.link.push(tag, Op::BeginStroke);
                    }
                    let points = self.brush.points(self.radius());
                    self.stats
                        .begin_stroke(self.strokes, self.brush.mode, points);
                    let erode = (self.brush.mode == Mode::Erode).then(Eroding::default);
                    let eroding = self.brush.mode == Mode::Uplift && self.brush.erosion > 0.0;
                    let uplift = eroding.then(|| Uplifting {
                        rising: self.brush.uplift_particles.then(RisingUplift::default),
                        ..Uplifting::default()
                    });
                    let sea = SeaStroke::of(
                        &self.brush,
                        self.world_km,
                        self.world_seed,
                        self.map.face_size(),
                    );
                    let mountains = builds_area(self.brush.mode).then(|| {
                        // The worker gets the ground of the area at its
                        // first build.
                        self.mountaineer.cancel();
                        Mountaining::new(self.brush.mode, self.brush.area_subtract())
                    });
                    let basin = (self.brush.mode == Mode::Basin).then(|| {
                        self.basiner.cancel();
                        let rain = self.world_rain;
                        let spec = self.brush.basin_spec(self.world_km, self.world_seed, rain);
                        Basining::new(self.brush.area_paint, spec)
                    });
                    self.stroke = Some(Active {
                        id: self.strokes,
                        stroke: Stroke::default(),
                        touched: [None; FACES],
                        sampled: None,
                        erode,
                        uplift,
                        layering: None,
                        ridge: None,
                        basin,
                        island: None,
                        folds: None,
                        mountains,
                        sea,
                        held: None,
                        ended: false,
                        reading: None,
                        finishing: None,
                        keeps_rivers: self.brush.mode == Mode::Coastline
                            && self.brush.inlet_kind != vale_terrain::InletKind::None,
                        fills_holes: self.brush.mode == Mode::Coastline,
                    });
                }
                Input::Sample(sample, time) => {
                    if let Some(active) = self.stroke.as_mut().filter(|a| !a.ended) {
                        // The first sample gives the radius of the line.
                        // A fracture zone of a held ocean ridge is not a new
                        // stroke.
                        let guide = active.ridge.as_ref().is_some_and(|r| r.guide.is_some());
                        if active.sampled.is_none() && !guide {
                            let (km, seed, n) =
                                (self.world_km, self.world_seed, self.map.face_size());
                            active.ridge = line_of(&self.brush, km, seed, n, sample.radius);
                            active.layering = self.brush.strata_shape().and_then(|shape| {
                                let lays = self.brush.lay_layers;
                                let map = self.map.snapshot();
                                let strata = Strata::new(map, shape, sample.radius, seed, lays)?;
                                Some(Layering {
                                    strata: Some(strata),
                                    lays,
                                    stamps: Vec::new(),
                                })
                            });
                            if self.brush.mode == Mode::IslandChain {
                                let island =
                                    Islanding::new(&self.brush, km, seed, n, sample.radius);
                                active.island = Some(island);
                            }
                            if self.brush.mode == Mode::Folds {
                                let radius = sample.radius;
                                let rain = self.world_rain;
                                let spec = self.brush.folds_spec(radius, km, seed, rain);
                                // The heightmap holds the ground from before
                                // the stroke.
                                let ground = self.map.snapshot();
                                let coarse = self.rivers.coarse().clone();
                                self.folder.begin(spec, ground, coarse);
                                active.folds = Some(Folding::default());
                            }
                            if let Some(mountains) = &mut active.mountains {
                                mountains.paint.radius = sample.radius;
                                mountains.paint.edge = self.brush.outline(outline_seed);
                            }
                            if let Some(basin) = &mut active.basin {
                                basin.paint.radius = sample.radius;
                                basin.paint.edge = self.brush.outline(outline_seed);
                            }
                            // The first stroke of the Mountains mode or of
                            // the Island mode starts a held area.
                            if active.mountains.is_some() && active.held.is_none() {
                                let spec = HeldSpec::area(self.brush.mode, &self.brush, km, seed);
                                active.held = Some(Held {
                                    mode: self.brush.mode,
                                    size: (self.brush.size_points, self.brush.lock),
                                    radius: sample.radius,
                                    drawn_flow: self.brush.flow,
                                    flow: self.brush.flow,
                                    spec,
                                    wanted: (spec, self.brush.flow),
                                    changed: time,
                                    apply: false,
                                });
                            }
                            let spec = match &active.ridge {
                                Some(Ridging {
                                    line: BrushLine::Ridge(line),
                                    ..
                                }) => Some(HeldSpec::Ridge(line.spec())),
                                Some(Ridging {
                                    line: BrushLine::Trench(line),
                                    ..
                                }) => Some(HeldSpec::Trench(line.spec())),
                                _ => None,
                            };
                            if let Some(spec) = spec {
                                active.held = Some(Held {
                                    mode: self.brush.mode,
                                    size: (self.brush.size_points, self.brush.lock),
                                    radius: sample.radius,
                                    drawn_flow: self.brush.flow,
                                    flow: self.brush.flow,
                                    spec,
                                    wanted: (spec, self.brush.flow),
                                    changed: time,
                                    apply: false,
                                });
                            }
                        }
                        active.sampled = Some(time);
                        if let Some(erode) = &mut active.erode {
                            erode.sample(&self.brush, sample);
                        } else {
                            let map = &self.map;
                            let level_at = |dir: V3| map.sample(dir);
                            let mut stamps = Vec::new();
                            active.stroke.add_sample(
                                &self.brush,
                                map.face_size(),
                                sample,
                                level_at,
                                &mut stamps,
                            );
                            if let Some(ridge) = &mut active.ridge {
                                ridge.extend(&stamps);
                                stamps.clear();
                            }
                            if let Some(basin) = &mut active.basin {
                                basin.extend(&stamps);
                                stamps.clear();
                            }
                            if let Some(island) = &mut active.island {
                                island.extend(&stamps);
                                stamps.clear();
                            }
                            if active.folds.is_some() {
                                self.folder.push(&stamps);
                                stamps.clear();
                            }
                            if let Some(mountains) = &mut active.mountains {
                                mountains.paint.extend(&stamps);
                                stamps.clear();
                            }
                            if let Some(sea) = &mut active.sea {
                                sea.extend(map, &stamps, time);
                                sea.hold(&self.brush, sample);
                                stamps.clear();
                            }
                            for stamp in &mut stamps {
                                set_world(
                                    stamp,
                                    &self.brush,
                                    map.face_size(),
                                    self.world_km,
                                    self.world_seed,
                                );
                                stamp.irregularity.seed = outline_seed;
                                // The relief of the noise mode needs heights.
                                if !self.height {
                                    stamp.relief = 0.0;
                                }
                                self.backlog.push(map.stamp_plan(stamp), time);
                            }
                            if let Some(uplift) = &mut active.uplift {
                                uplift.stamps.extend(stamps);
                            } else if let Some(layering) = &mut active.layering {
                                layering.stamps.extend(stamps);
                            }
                        }
                    }
                }
                Input::Up => {
                    if let Some(active) = self.stroke.as_mut().filter(|a| !a.ended) {
                        active.ended = true;
                        tracing::info!(stroke = active.id, "stroke.up");
                        let map = &self.map;
                        let mut stamps = Vec::new();
                        active
                            .stroke
                            .finish(&self.brush, map.face_size(), &mut stamps);
                        if let Some(ridge) = &mut active.ridge {
                            ridge.extend(&stamps);
                            stamps.clear();
                            // A fracture zone that the line cannot take
                            // changes nothing.
                            if let Some(guide) = ridge.guide.take()
                                && let BrushLine::Ridge(line) = &mut ridge.line
                                && line.add_guide(&guide)
                            {
                                ridge.resend();
                            }
                            // The heightmap holds the ground from before
                            // the stroke.
                            if let BrushLine::Hotspot(line) = &mut ridge.line {
                                line.finish(map);
                            }
                        }
                        if let Some(basin) = &mut active.basin {
                            basin.extend(&stamps);
                            stamps.clear();
                            let time = active.sampled.unwrap_or_else(Instant::now);
                            let changed = basin.end_stroke();
                            // The first stroke that gives an area makes a held
                            // basin.
                            if changed && active.held.is_none() && !basin.paint.area.is_empty() {
                                let spec = HeldSpec::Basin(basin.spec);
                                active.held = Some(Held {
                                    mode: Mode::Basin,
                                    size: (self.brush.size_points, self.brush.lock),
                                    radius: basin.paint.radius,
                                    drawn_flow: self.brush.flow,
                                    flow: self.brush.flow,
                                    spec,
                                    wanted: (spec, self.brush.flow),
                                    changed: time,
                                    apply: false,
                                });
                            }
                            if active.held.is_none() {
                                basin.stale = false;
                            }
                        }
                        if let Some(island) = &mut active.island {
                            island.extend(&stamps);
                            stamps.clear();
                        }
                        if active.folds.is_some() {
                            self.folder.push(&stamps);
                            self.folder.end();
                            stamps.clear();
                        }
                        if let Some(mountains) = &mut active.mountains {
                            mountains.paint.extend(&stamps);
                            stamps.clear();
                        }
                        if let Some(sea) = &mut active.sea {
                            let time = active.sampled.unwrap_or_else(Instant::now);
                            sea.extend(map, &stamps, time);
                            stamps.clear();
                        }
                        for stamp in &mut stamps {
                            set_world(
                                stamp,
                                &self.brush,
                                map.face_size(),
                                self.world_km,
                                self.world_seed,
                            );
                            stamp.irregularity.seed = outline_seed;
                            if !self.height {
                                stamp.relief = 0.0;
                            }
                            let time = active.sampled.unwrap_or_else(Instant::now);
                            self.backlog.push(map.stamp_plan(stamp), time);
                        }
                        if let Some(uplift) = &mut active.uplift {
                            uplift.stamps.extend(stamps);
                        } else if let Some(layering) = &mut active.layering {
                            layering.stamps.extend(stamps);
                        }
                        self.outlines = self.outlines.wrapping_add(1);
                    }
                }
            }
            self.inputs.pop_front();
        }
    }
}
