//! The stamps of the brush modes, the erosion steps, and the levels from before a stroke.

use super::blur::Blurred;
use super::*;
use crate::par;

impl Heightmap {
    /// The texels that a stamp can touch.
    pub fn stamp_plan(&self, stamp: &Stamp) -> StampPlan {
        let radius = stamp.radius.clamp(1e-6, MAX_BRUSH_RADIUS);
        // The shader works with 32-bit numbers. A slope minus a multiple of
        // 1/16 is exact there. No slope is more than 65535.
        let talus = ((stamp.talus * 16.0).round() / 16.0).clamp(0.0, 65536.0);
        let step = FRAC_PI_2 / self.n as f64;
        let (strength, scale) = if matches!(stamp.mode, Mode::Warp | Mode::Noise | Mode::Coastline)
        {
            // The noise changes too fast for the texels below 2 texel steps.
            // The shader gets the same 32-bit feature size.
            let scale = f64::from(stamp.scale.max(2.0 * step) as f32);
            let strength = match stamp.mode {
                Mode::Warp => stamp.strength.clamp(0.0, radius),
                Mode::Coastline => f64::from(stamp.strength.max(0.0) as f32),
                _ => stamp.strength,
            };
            (strength, scale)
        } else if stamp.mode == Mode::Paint {
            // The shader gets the same 32-bit opacity.
            let opacity = stamp.strength.clamp(0.0, 1.0) as f32;
            (f64::from(opacity), stamp.scale)
        } else if stamp.mode == Mode::Shape {
            // The shader gets the same 32-bit bend.
            let bend = SHAPE_BEND.powf(stamp.strength.clamp(-1.0, 1.0));
            (f64::from(bend as f32), stamp.scale)
        } else {
            (stamp.strength, stamp.scale)
        };
        // The shape mode reads the texels in half the radius.
        let reach = if stamp.mode == Mode::Shape { 0.5 } else { 0.25 };
        // The shader gets the same 32-bit inlets.
        let round = |v: f64| f64::from(v as f32);
        let inlet = Inlet {
            width: round(stamp.inlet.width),
            depth: round(stamp.inlet.depth),
            reach: round(stamp.inlet.reach),
            ..stamp.inlet
        };
        // The relief of a coastline stamp is the weight of each octave.
        let relief = match stamp.mode {
            Mode::Coastline => round(coast_gain(stamp)),
            _ => stamp.relief,
        };
        let lower = match stamp.mode {
            Mode::Coastline => round(stamp.lower.max(0.0)),
            _ => stamp.lower,
        };
        let rects = std::array::from_fn(|face| brush_rect(self.n, face, stamp.center, radius));
        let shore =
            (stamp.mode == Mode::Coastline).then(|| Arc::new(self.shore_field(stamp, &rects)));
        StampPlan {
            stamp: Stamp {
                radius,
                talus,
                strength,
                lower,
                scale,
                relief,
                inlet,
                irregularity: outline_of(&Stamp { radius, ..*stamp }, self.n),
                ..*stamp
            },
            rects,
            reach: ((radius / (FRAC_PI_2 / self.n as f64)) * reach).max(1.0) as usize,
            elevation: self.elevation(),
            shore,
        }
    }

    /// Applies one stamp. Returns the number of texels that it visited.
    pub fn stamp(&mut self, stamp: &Stamp) -> usize {
        if matches!(
            stamp.mode,
            Mode::Erode
                | Mode::OceanRidge
                | Mode::Range
                | Mode::Folds
                | Mode::Tilt
                | Mode::Mountains
                | Mode::Island
                | Mode::Compress
                | Mode::Land
                | Mode::Basin
                | Mode::Seamounts
                | Mode::AbyssalHills
                | Mode::Margin
                | Mode::Hotspot
                | Mode::IslandChain
                | Mode::Plateau
                | Mode::Trench
                | Mode::Scarp
        ) {
            return 0;
        }
        let plan = self.stamp_plan(stamp);
        self.run_stamp(&plan)
    }

    /// Applies the plan of one stamp, as the GPU does. Returns the number of
    /// texels that it visited.
    pub fn run_stamp(&mut self, plan: &StampPlan) -> usize {
        if matches!(plan.stamp.mode, Mode::Warp | Mode::Push) {
            return self.offset_stamp(plan);
        }
        let mut visited = 0;
        for (face, rect) in plan.rects.into_iter().enumerate() {
            if let Some(rect) = rect {
                visited += match plan.stamp.mode {
                    Mode::Weather => self.weather_face(face, rect, &plan.stamp),
                    _ => self.stamp_face(face, rect, plan),
                };
                self.mark_dirty(face, rect);
            }
        }
        visited
    }

    /// Applies stamps of the uplift mode, in order, on all threads. The result
    /// is that of `stamp`.
    pub(crate) fn uplift_all(&mut self, stamps: &[Stamp]) {
        let plans: Vec<StampPlan> = stamps.iter().map(|stamp| self.stamp_plan(stamp)).collect();
        debug_assert!(plans.iter().all(|plan| plan.stamp.mode == Mode::Uplift));
        let rects = plans.iter().flat_map(|plan| {
            let rects = plan.rects.iter().enumerate();
            rects.filter_map(|(face, rect)| Some((face, (*rect)?)))
        });
        let rects: Vec<_> = rects.collect();
        self.rewrite_tiles(&rects, |map, face, tile| {
            let mut map = map.snapshot();
            for plan in &plans {
                if let Some(rect) = plan.rects[face].and_then(|rect| rect.common(tile)) {
                    map.stamp_face(face, rect, plan);
                }
            }
            let mut levels = Vec::new();
            map.read_rect(face, tile, &mut levels);
            levels
        });
    }

    /// Sets each tile that has a part of `rects` to the levels of `f`, on all
    /// threads. `f` gets this map from before the call, the face, and the
    /// rectangle of the tile.
    pub(crate) fn rewrite_tiles(
        &mut self,
        rects: &[(usize, TexelRect)],
        f: impl Fn(&Heightmap, usize, TexelRect) -> Vec<u16> + Sync,
    ) {
        let (t, n) = (self.tile, self.n);
        let mut tiles = BTreeSet::new();
        for &(face, rect) in rects {
            for row in rect.y0 / t..rect.y1.div_ceil(t) {
                tiles.extend((rect.x0 / t..rect.x1.div_ceil(t)).map(|column| (face, row, column)));
            }
        }
        let tiles: Vec<(usize, TexelRect)> = (tiles.into_iter())
            .map(|(face, row, column)| {
                let rect = TexelRect {
                    x0: column * t,
                    y0: row * t,
                    x1: ((column + 1) * t).min(n),
                    y1: ((row + 1) * t).min(n),
                };
                (face, rect)
            })
            .collect();
        let map = &*self;
        let levels = par::tasks(tiles.len(), |k| f(map, tiles[k].0, tiles[k].1));
        for ((face, rect), levels) in tiles.into_iter().zip(levels) {
            self.store_rect_changed(face, rect, &levels);
        }
    }

    fn stamp_face(&mut self, face: usize, rect: TexelRect, plan: &StampPlan) -> usize {
        let (stamp, reach) = (&plan.stamp, plan.reach);
        let (t, base) = (self.tile, self.base);
        let falloff = Falloff::new(face, stamp, self.n);
        // The smooth mode and the shape mode read neighbors, so they need the
        // values from before.
        let blurred = (stamp.mode == Mode::Smooth).then(|| Blurred::new(self, face, rect, reach));
        // Near a face edge, the neighbors are on the next face.
        let (bx, by) = (rect.x0 as i64 - reach as i64, rect.y0 as i64 - reach as i64);
        let (bw, bh) = (rect.x1 - rect.x0 + 2 * reach, rect.y1 - rect.y0 + 2 * reach);
        let before = if stamp.mode == Mode::Shape {
            self.read_past_edges(face, bx, by, bw, bh)
        } else {
            Vec::new()
        };
        let old_at = |x: usize, y: usize| f64::from(before[y * bw + x]);
        let (channels, window) = match (&self.stroke_rivers, stamp.mode) {
            (Some(rivers), Mode::Coastline) => rivers.clone(),
            _ => (self.channels.clone(), self.window.clone()),
        };
        let face_size = self.n;
        let elevation = self.elevation();
        let sea = f64::from(elevation.sea_level());
        let channel_size = channels.as_ref().map_or(0.0, |c| c.size() as f64);
        let n = self.n as f64;
        let cut = ChannelCut {
            shape: stamp.channel,
            depth: stamp.strength,
            texel: FRAC_PI_2 / n,
        };
        // The level of a texel after the cut of the channels. The window
        // comes first. With no channel map, no river is near.
        let lines = |x: usize, y: usize, p: V3, straight: bool| {
            lines_at(
                channels.as_deref(),
                window.as_deref(),
                (face, x, y, face_size),
                p,
                straight,
            )
        };
        let carve = |x: usize, y: usize, fu: f64, fv: f64, old: f64, rate: f64| {
            let p = face_dir(face, fu, fv);
            let (lines, bin) = lines(x, y, p, false)?;
            Some(lines.lowered(bin, p, old, rate, &cut))
        };
        let octaves = stamp_octaves(stamp, self.n);
        // The uplift mode has its outline in its rate.
        let irregular = stamp.mode != Mode::Uplift && stamp.irregularity.amount > 0.0;
        let (relief_base, relief_span) = noise_relief(elevation);
        // The ridge height at a texel. The window comes first. With no
        // channel map, no river is near, so the ridge has its full height.
        let ridge = |x: usize, y: usize, fu: f64, fv: f64| {
            // The place of the texel in the window. On the face of the
            // window, the place is exact.
            let in_window = window.as_ref().and_then(|channels| {
                let window = channels.window();
                let (u, v) = if window.face == face {
                    window.channel_of_texel(x as i64, y as i64)
                } else {
                    window.channel_of_dir(face_dir(face, fu, fv))?
                };
                channels.ridge(u, v)
            });
            in_window.or_else(|| {
                // The place of the texel in the channel map.
                let at = |x: usize| (x as f64 + 0.5) * channel_size / n - 0.5;
                match &channels {
                    Some(channels) => Some(channels.ridge(face, at(x), at(y))),
                    None => Some(1.0),
                }
            })
        };
        // The fill level at a texel. The window comes first.
        let fill = |x: usize, y: usize, fu: f64, fv: f64| {
            let in_window = window.as_ref().and_then(|channels| {
                let window = channels.window();
                let (u, v) = if window.face == face {
                    window.channel_of_texel(x as i64, y as i64)
                } else {
                    window.channel_of_dir(face_dir(face, fu, fv))?
                };
                channels.fill_level(u, v)
            });
            in_window.or_else(|| {
                let at = |x: usize| (x as f64 + 0.5) * channel_size / n - 0.5;
                Some(channels.as_ref()?.fill_level(face, at(x), at(y)))
            })
        };
        // The lists of a stroke stay for its next stamps, while its rivers
        // and the settings of its inlets stay.
        let key = Some((stamp.inlet, stamp.channel.reference));
        let mut inlet_near = std::mem::take(&mut self.inlet_near);
        if self.stroke.is_none() || inlet_near.key != key {
            inlet_near = InletNear {
                key,
                lists: HashMap::new(),
            };
        }
        for ty in rect.y0 / t..=(rect.y1 - 1) / t {
            for tx in rect.x0 / t..=(rect.x1 - 1) / t {
                let index = (face * self.per_side + ty) * self.per_side + tx;
                // The paint mode and the coastline mode read the tile from
                // the start of the stroke.
                // A tile that the stroke did not change is the same as at its
                // start.
                let start = match (&self.stroke, stamp.mode) {
                    (Some(saved), Mode::Paint | Mode::Coastline) => saved
                        .tiles
                        .get(&index)
                        .map(|tile| (tile.clone(), saved.base)),
                    _ => None,
                };
                let field = plan.shore.as_deref();
                let shore = field.and_then(|field| Some((field, field.tile(index)?)));
                let tile = &mut self.tiles[index];
                let start = start.unwrap_or_else(|| (tile.clone(), base));
                let mut texels = Texels::Shared(tile.as_deref());
                for y in rect.y0.max(ty * t)..rect.y1.min((ty + 1) * t) {
                    let fv = self.flat[y];
                    for x in rect.x0.max(tx * t)..rect.x1.min((tx + 1) * t) {
                        let fu = self.flat[x];
                        let Some(mut amount) = falloff.texel(x, y, &self.flat) else {
                            continue;
                        };
                        if irregular {
                            let p = face_dir(face, fu, fv);
                            let by = stamp.irregularity;
                            let bend = outline_bend(p, stamp.radius, by, octaves);
                            amount = stamp.flow * outline_weight(p, stamp, bend, self.n);
                        }
                        let offset = (y - ty * t) * t + (x - tx * t);
                        let old_level = texels.get(offset, base);
                        let old = f64::from(old_level);
                        let new = match stamp.mode {
                            Mode::Uplift
                                if stamp.relief > 0.0 || stamp.irregularity.amount > 0.0 =>
                            {
                                let p = face_dir(face, fu, fv);
                                let rate =
                                    UpliftRate::new(p, stamp, octaves).at(p, stamp, face_size);
                                old + amount * stamp.strength * rate
                            }
                            Mode::Raise | Mode::Uplift => old + amount * stamp.strength,
                            Mode::Lower => old - amount * stamp.strength,
                            Mode::Flatten => old + (f64::from(stamp.level) - old) * amount.min(1.0),
                            Mode::Paint => {
                                let start = start.0.as_ref().map_or(start.1, |tile| tile[offset]);
                                let start = f64::from(start);
                                let cap = start + (f64::from(stamp.level) - start) * stamp.strength;
                                old + (cap - old) * amount.min(1.0)
                            }
                            Mode::Terrace => {
                                old + (terrace_level(old, sea, stamp.level) - old) * amount.min(1.0)
                            }
                            Mode::Erode
                            | Mode::OceanRidge
                            | Mode::Range
                            | Mode::Folds
                            | Mode::Tilt
                            | Mode::Mountains
                            | Mode::Island
                            | Mode::Compress
                            | Mode::Land
                            | Mode::Basin
                            | Mode::Seamounts
                            | Mode::AbyssalHills
                            | Mode::Margin
                            | Mode::Hotspot
                            | Mode::IslandChain
                            | Mode::Plateau
                            | Mode::Trench
                            | Mode::Scarp => continue,
                            Mode::Shape => {
                                // The place of the texel in `before`.
                                let (x, y) = (x - rect.x0 + reach, y - rect.y0 + reach);
                                let r = reach as i64;
                                let (mut low, mut high) = (old, old);
                                for j in -4..=4 {
                                    for i in -4..=4 {
                                        let xi = (x as i64 + i * r / 4) as usize;
                                        let yj = (y as i64 + j * r / 4) as usize;
                                        let level = old_at(xi, yj);
                                        low = low.min(level);
                                        high = high.max(level);
                                    }
                                }
                                let target = shape_level(old, low, high, stamp.strength, sea);
                                old + (target - old) * amount.min(1.0)
                            }
                            Mode::Noise => {
                                let p = face_dir(face, fu, fv);
                                let value = fractal(p, stamp, octaves);
                                let height = ((old - relief_base) / relief_span).clamp(0.0, 1.0);
                                let relief = stamp.relief.clamp(0.0, 1.0);
                                let gain = 1.0 - relief + relief * height;
                                let size = if value > 0.0 {
                                    stamp.strength
                                } else {
                                    stamp.lower
                                };
                                old + amount * size * value * gain
                            }
                            Mode::Coastline => {
                                let start = start.0.as_ref().map_or(start.1, |tile| tile[offset]);
                                let start = f64::from(start);
                                let p = face_dir(face, fu, fv);
                                let value = coast_noise(p, stamp, octaves);
                                let profile = shore.map(|(field, _)| &*field.profile);
                                let shore = shore.map(|(field, tile)| field.shore(tile, offset));
                                let lines = match stamp.inlet.kind {
                                    InletKind::None => None,
                                    // The fjords follow the straightened rivers.
                                    kind => lines(x, y, p, kind == InletKind::Fjord),
                                };
                                // The texels of a bin share its list of curves.
                                let lines = lines.map(|(lines, bin)| {
                                    let key = (std::ptr::from_ref(lines) as usize, bin);
                                    let near = inlet_near.lists.entry(key).or_insert_with(|| {
                                        inlet_curves(stamp, lines, bin, cut.texel)
                                    });
                                    (lines, &near[..])
                                });
                                let target = coast_target(
                                    start, sea, value, shore, stamp, lines, p, cut.texel, profile,
                                );
                                coast_step(old, target, sea, shore, amount.min(1.0))
                            }
                            Mode::Carve => {
                                let rate = amount * stamp.strength;
                                let Some(new) = carve(x, y, fu, fv, old, rate) else {
                                    continue;
                                };
                                new.round().max(old.min(sea))
                            }
                            Mode::Ridge => {
                                if old < sea {
                                    continue;
                                }
                                let Some(ridge) = ridge(x, y, fu, fv) else {
                                    continue;
                                };
                                old + amount * stamp.strength * ridge
                            }
                            Mode::Deposit => {
                                if old < sea {
                                    continue;
                                }
                                let Some(level) = fill(x, y, fu, fv) else {
                                    continue;
                                };
                                old + (level - old).max(0.0) * amount.min(1.0)
                            }
                            Mode::Weather => unreachable!("`stamp` sends it to `weather_face`"),
                            Mode::Warp | Mode::Push => {
                                unreachable!("`stamp` sends it to `offset_stamp`")
                            }
                            Mode::Smooth => {
                                let blurred = blurred.as_ref().expect("the mode is smooth");
                                old + (blurred.level(x, y) - old) * amount.min(1.0)
                            }
                        };
                        let new = new.round().clamp(0.0, 65535.0);
                        let new = stamp.limits.apply(old, new) as u16;
                        if new == old_level {
                            continue;
                        }
                        if let Texels::Shared(_) = texels {
                            save_tile(&mut self.stroke, &mut self.changed, index, tile);
                            let tile = tile.get_or_insert_with(|| vec![base; t * t].into());
                            texels = Texels::Owned(Arc::make_mut(tile));
                        }
                        texels.set(offset, new);
                    }
                }
            }
        }
        if self.stroke.is_some() && stamp.mode == Mode::Coastline {
            self.inlet_near = inlet_near;
        }
        (rect.x1 - rect.x0) * (rect.y1 - rect.y0)
    }

    /// Changes the texels by the drops and the rises of one step of the erode
    /// brush, as `ErodeStep::change_at` gives them. The levels stay in 0 to
    /// 65535. A texel does not go below the floor or above the ceiling of the
    /// step, and a texel outside the limits of the step stays. Returns the
    /// number of texels that changed.
    pub fn erode(&mut self, step: &ErodeStep) -> usize {
        let (t, base, n) = (self.tile, self.base, self.n);
        let limits = step.limits();
        let mut changed = 0;
        for (face, rect) in step.rects().into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            assert!(rect.x1 <= n && rect.y1 <= n, "the face size");
            let before = changed;
            let nets = net_drops(step, n, face, rect);
            let width = rect.x1 - rect.x0;
            for ty in rect.y0 / t..=(rect.y1 - 1) / t {
                for tx in rect.x0 / t..=(rect.x1 - 1) / t {
                    let index = (face * self.per_side + ty) * self.per_side + tx;
                    let tile = &mut self.tiles[index];
                    let mut texels = Texels::Shared(tile.as_deref());
                    for y in rect.y0.max(ty * t)..rect.y1.min((ty + 1) * t) {
                        for x in rect.x0.max(tx * t)..rect.x1.min((tx + 1) * t) {
                            let drop = f64::from(nets[(y - rect.y0) * width + x - rect.x0]);
                            if drop == 0.0 {
                                continue;
                            }
                            let offset = (y - ty * t) * t + (x - tx * t);
                            let old = f64::from(texels.get(offset, base));
                            let new = limits.apply(old, (old - drop).clamp(0.0, 65535.0));
                            let (old, new) = (old as u16, new as u16);
                            if new == old {
                                continue;
                            }
                            if let Texels::Shared(_) = texels {
                                save_tile(&mut self.stroke, &mut self.changed, index, tile);
                                let tile = tile.get_or_insert_with(|| vec![base; t * t].into());
                                texels = Texels::Owned(Arc::make_mut(tile));
                            }
                            texels.set(offset, new);
                            changed += 1;
                        }
                    }
                }
            }
            if changed > before {
                self.mark_dirty(face, rect);
            }
        }
        changed
    }

    /// Applies one weather stamp to one face. Each pair of texels that are
    /// side by side in the rectangle moves a whole number of levels from the
    /// higher texel to the lower one. All pairs read the levels from before
    /// the stamp. No ground moves across a face edge. A pair moves a quarter
    /// at most of the room from the higher texel down to the floor, and of
    /// the room from the lower texel up to the ceiling. A pair with a texel
    /// outside the limits does not move.
    fn weather_face(&mut self, face: usize, rect: TexelRect, stamp: &Stamp) -> usize {
        let falloff = Falloff::new(face, stamp, self.n);
        let (w, h) = (rect.x1 - rect.x0, rect.y1 - rect.y0);
        // The effect at each texel, with a margin of one texel of zeros.
        let row = w + 2;
        let mut amounts = vec![0.0; row * (h + 2)];
        for y in 0..h {
            for x in 0..w {
                let amount = falloff.texel(rect.x0 + x, rect.y0 + y, &self.flat);
                amounts[(y + 1) * row + x + 1] = amount.unwrap_or(0.0);
            }
        }
        let mut old = Vec::with_capacity(w * h);
        self.read_rect(face, rect, &mut old);
        for y in 0..h {
            for x in 0..w {
                let at = (y + 1) * row + x + 1;
                let level = f64::from(old[y * w + x]);
                let mut new = level;
                // The neighbor in `amounts`, and its distance in `old`.
                let across = w as isize;
                let steps = [
                    (at - 1, -1),
                    (at + 1, 1),
                    (at - row, -across),
                    (at + row, across),
                ];
                for (near, step) in steps {
                    // A pair with a texel outside the rectangle has no weight.
                    let weight = amounts[at].min(amounts[near]).min(1.0);
                    if weight <= 0.0 {
                        continue;
                    }
                    let other = f64::from(old[(y * w + x).wrapping_add_signed(step)]);
                    let drop = level - other;
                    let over = drop.abs() - stamp.talus;
                    if over > 0.0 {
                        let room = stamp.limits.pair_room(level.max(other), level.min(other));
                        new -= drop.signum() * (weight * over * 0.125).floor().min(room);
                    }
                }
                // A texel loses at most half of each drop, so the new level
                // is between the old levels of the pair texels.
                self.set(face, rect.x0 + x, rect.y0 + y, new as u16);
            }
        }
        w * h
    }

    /// Applies one warp stamp or push stamp. Each face reads the levels from
    /// before the stamp. Returns the number of texels that it visited.
    fn offset_stamp(&mut self, plan: &StampPlan) -> usize {
        let faces = plan.rects.iter().enumerate();
        let faces = faces.filter_map(|(face, rect)| Some((face, (*rect)?)));
        let new: Vec<_> = faces
            .map(|(face, rect)| (face, rect, self.offset_face(face, rect, &plan.stamp)))
            .collect();
        let mut visited = 0;
        for (face, rect, levels) in new {
            let w = rect.x1 - rect.x0;
            for (i, level) in levels.into_iter().enumerate() {
                self.set(face, rect.x0 + i % w, rect.y0 + i / w, level);
            }
            visited += w * (rect.y1 - rect.y0);
        }
        visited
    }

    /// The levels of a rectangle of one face after one warp stamp or push
    /// stamp, row by row.
    pub(super) fn offset_face(&self, face: usize, rect: TexelRect, stamp: &Stamp) -> Vec<u16> {
        let mut levels = Vec::with_capacity((rect.x1 - rect.x0) * (rect.y1 - rect.y0));
        for y in rect.y0..rect.y1 {
            for x in rect.x0..rect.x1 {
                let p = self.texel_dir(face, x, y);
                let offset = match stamp.mode {
                    Mode::Push => push_offset(stamp, self.n, p),
                    _ => warp_offset(stamp, self.n, p),
                };
                let old = self.texel(face, x, y);
                levels.push(if offset == [0.0; 3] {
                    old
                } else {
                    let new = self.level_between(normalize(add(p, offset)), true).round();
                    stamp.limits.apply(f64::from(old), new) as u16
                });
            }
        }
        levels
    }

    /// The level of a texel from before the stroke. With no stroke, it is the
    /// level of the texel.
    pub(crate) fn level_before(&self, face: usize, x: usize, y: usize) -> u16 {
        let saved = self.stroke.as_ref();
        match saved.and_then(|saved| Some((saved, saved.tiles.get(&self.tile_index(face, x, y))?)))
        {
            Some((_, Some(tile))) => tile[self.offset(x, y)],
            Some((saved, None)) => saved.base,
            None => self.texel(face, x, y),
        }
    }
}

/// The smallest number of texels of a rectangle for which `net_drops`
/// uses threads.
const THREAD_TEXELS: usize = 1 << 16;

/// The net drops of `step` at the texels of `rect` on `face`, row by row.
/// A large rectangle uses all threads.
fn net_drops(step: &ErodeStep, n: usize, face: usize, rect: TexelRect) -> Vec<i32> {
    let rows: Vec<usize> = (rect.y0..rect.y1).collect();
    let nets = move |ys: &[usize]| {
        let mut out = Vec::with_capacity(ys.len() * (rect.x1 - rect.x0));
        for &y in ys {
            out.extend((rect.x0..rect.x1).map(|x| step.net_at(n, face, x, y) as i32));
        }
        out
    };
    if rows.len() * (rect.x1 - rect.x0) < THREAD_TEXELS {
        return nets(&rows);
    }
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get());
    let chunk = rows.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (rows.chunks(chunk))
            .map(|ys| scope.spawn(move || nets(ys)))
            .collect();
        (handles.into_iter())
            .flat_map(|h| h.join().unwrap())
            .collect()
    })
}
