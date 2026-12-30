//! The strokes of the heightmap, and its undo and redo steps.

use super::*;

/// The largest body of old sea, in texels, that `fill_coast_holes` lifts after
/// new land cut it off.
const LAGOON_TEXELS: usize = 512;

/// The number of a texel in no body of water.
const NO_WATER: u32 = u32::MAX;

/// The bodies of water in some tiles.
struct Water {
    /// The number of the body of each texel, tile by tile.
    bodies: Vec<u32>,
    /// The number of texels of each body.
    sizes: Vec<usize>,
    /// Whether each body goes on past the tiles.
    open: Vec<bool>,
}

impl Heightmap {
    /// Starts a stroke that moves the rock layers with the ground.
    pub fn begin_stroke(&mut self) {
        self.begin_stroke_with(RockRule::Move, 0, 0.0);
    }

    /// Starts a stroke. At its end, the rock changes by the rule. If the
    /// stroke sets the rock, the rule has no effect. `seed` gives the layers
    /// of `RockRule::New`, and an equal seed gives equal layers. `reach` is
    /// `ROCK_LIFT_KM` as an angle on the world, in radians.
    pub fn begin_stroke_with(&mut self, rule: RockRule, seed: u64, reach: f64) {
        self.rock_rule = rule;
        self.rock_seed = (seed, reach);
        self.stroke = Some(Saved {
            base: self.base,
            tiles: HashMap::new(),
            rock: Some(self.rock.clone()),
            rock_bytes: 0,
        });
        self.stroke_rivers = Some((self.channels.clone(), self.window.clone()));
        self.inlet_near = InletNear::default();
        self.shore = shore::ShoreCache::default();
    }

    pub(crate) fn in_stroke(&self) -> bool {
        self.stroke.is_some()
    }

    /// The face and the texel next to a texel, where `x` and `y` can be one
    /// texel past the face edge.
    pub(super) fn neighbor(&self, face: usize, x: i64, y: i64) -> (usize, usize, usize) {
        let n = self.n as i64;
        if (0..n).contains(&x) && (0..n).contains(&y) {
            return (face, x as usize, y as usize);
        }
        let flat = |i: i64| unwarp((i as f64 + 0.5) / self.n as f64 * 2.0 - 1.0);
        self.texel_of(face_dir(face, flat(x), flat(y)))
    }

    /// Lifts the holes of sea that the open stroke made in the land. A hole is
    /// a body of water with no water from before the stroke, or a body that
    /// new land cut off from its sea. A cut-off body of more than
    /// `LAGOON_TEXELS` texels stays, and a lake from before the stroke stays.
    /// Two texels below sea level are in one body if a chain of such texels
    /// joins them, each next to the one before it along a row or a column.
    /// The search runs on the tiles that the stroke changed and the tiles
    /// next to them. Land that went below sea level becomes low land, at or
    /// below its level at the start of the stroke. Old sea goes to the lowest
    /// level of land. Returns the rectangles that changed. Outside a stroke,
    /// nothing changes.
    pub fn fill_coast_holes(&mut self) -> Vec<(usize, TexelRect)> {
        let Some(saved) = &self.stroke else {
            return Vec::new();
        };
        let Ok(sea) = u16::try_from(self.elevation().sea_level()) else {
            return Vec::new();
        };
        let (t, n) = (self.tile, self.n as i64);
        let changed: Vec<usize> = {
            let mut list: Vec<usize> = saved.tiles.keys().copied().collect();
            list.sort_unstable();
            list
        };
        if changed.is_empty() {
            return Vec::new();
        }
        // The tiles of the search: the changed tiles and the tiles next to
        // them, also across a face edge.
        let mut slots: HashMap<usize, usize> = HashMap::new();
        let mut region = Vec::new();
        for &index in &changed {
            let (face, rect) = self.tile_rect(index);
            let middle = |a: usize, b: usize| ((a + b) / 2) as i64;
            let (cx, cy) = (middle(rect.x0, rect.x1), middle(rect.y0, rect.y1));
            for j in -1..=1i64 {
                for i in -1..=1i64 {
                    let (x, y) = (cx + i * t as i64, cy + j * t as i64);
                    let clamp = |c: i64| c.clamp(-1, n);
                    let (f, x, y) = self.neighbor(face, clamp(x), clamp(y));
                    let tile = self.tile_index(f, x, y);
                    slots.entry(tile).or_insert_with(|| {
                        region.push(tile);
                        region.len() - 1
                    });
                }
            }
        }
        // The level of a texel at the start of the stroke.
        let start = |index: usize, offset: usize| match saved.tiles.get(&index) {
            Some(tile) => tile.as_ref().map_or(saved.base, |tile| tile[offset]),
            None => self.tiles[index]
                .as_ref()
                .map_or(self.base, |tile| tile[offset]),
        };
        let now = |index: usize, offset: usize| {
            self.tiles[index]
                .as_ref()
                .map_or(self.base, |tile| tile[offset])
        };
        // The bodies of water at the start of the stroke, and those now.
        let old = self.water(&region, &slots, |index, offset| start(index, offset) < sea);
        let new = self.water(&region, &slots, |index, offset| now(index, offset) < sea);
        // The old body of each body of now, if it has one.
        let mut parent = vec![None; new.sizes.len()];
        for (at, &body) in new.bodies.iter().enumerate() {
            if body != NO_WATER && old.bodies[at] != NO_WATER {
                parent[body as usize].get_or_insert(old.bodies[at] as usize);
            }
        }
        // The largest part of each old body is its sea or its lake. A body at
        // the edge of the search can be larger than its part there.
        let rank = |body: usize| (new.open[body], new.sizes[body]);
        let mut main = vec![None; old.sizes.len()];
        for (body, parent) in parent.iter().enumerate() {
            let Some(parent) = *parent else { continue };
            if main[parent].is_none_or(|m| rank(body) > rank(m)) {
                main[parent] = Some(body);
            }
        }
        let hole = |body: u32| {
            let body = body as usize;
            match parent[body] {
                None => !new.open[body],
                Some(p) => {
                    main[p] != Some(body) && !new.open[body] && new.sizes[body] <= LAGOON_TEXELS
                }
            }
        };
        let mut lifts = Vec::new();
        for (slot, &index) in region.iter().enumerate() {
            let (face, rect) = self.tile_rect(index);
            let mut part: Option<TexelRect> = None;
            let mut offsets = Vec::new();
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let offset = self.offset(x, y);
                    let body = new.bodies[slot * t * t + offset];
                    if body == NO_WATER || !hole(body) {
                        continue;
                    }
                    // The floor of the hole becomes a low hill, so the land
                    // has no flat patch there.
                    let hill = sea.saturating_add(sea - now(index, offset));
                    offsets.push((offset, hill.min(start(index, offset)).max(sea)));
                    let one = TexelRect {
                        x0: x,
                        y0: y,
                        x1: x + 1,
                        y1: y + 1,
                    };
                    part = Some(part.map_or(one, |p| p.union(one)));
                }
            }
            if let Some(part) = part {
                lifts.push((index, face, part, offsets));
            }
        }
        let base = self.base;
        let mut rects = Vec::new();
        for (index, face, part, offsets) in lifts {
            let tile = &mut self.tiles[index];
            save_tile(&mut self.stroke, &mut self.changed, index, tile);
            let texels = Arc::make_mut(tile.get_or_insert_with(|| vec![base; t * t].into()));
            for (offset, level) in offsets {
                texels[offset] = level;
            }
            self.mark_dirty(face, part);
            rects.push((face, part));
        }
        rects
    }

    /// The bodies of water in the tiles of `region`. `slots` gives the place
    /// of a tile in `region`, and `wet` tells if a texel of a tile is water.
    fn water(
        &self,
        region: &[usize],
        slots: &HashMap<usize, usize>,
        wet: impl Fn(usize, usize) -> bool,
    ) -> Water {
        let t = self.tile;
        let mut water = Water {
            bodies: vec![NO_WATER; region.len() * t * t],
            sizes: Vec::new(),
            open: Vec::new(),
        };
        let mut queue = Vec::new();
        for (slot, &index) in region.iter().enumerate() {
            let (face, rect) = self.tile_rect(index);
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let at = slot * t * t + self.offset(x, y);
                    if water.bodies[at] != NO_WATER || !wet(index, self.offset(x, y)) {
                        continue;
                    }
                    let body = water.sizes.len() as u32;
                    water.bodies[at] = body;
                    let (mut size, mut open) = (0, false);
                    queue.push((face, x, y));
                    while let Some((face, x, y)) = queue.pop() {
                        size += 1;
                        let (x, y) = (x as i64, y as i64);
                        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                            let (f, nx, ny) = self.neighbor(face, x + dx, y + dy);
                            let index = self.tile_index(f, nx, ny);
                            let offset = self.offset(nx, ny);
                            let Some(&slot) = slots.get(&index) else {
                                open |= wet(index, offset);
                                continue;
                            };
                            let at = slot * t * t + offset;
                            if water.bodies[at] == NO_WATER && wet(index, offset) {
                                water.bodies[at] = body;
                                queue.push((f, nx, ny));
                            }
                        }
                    }
                    water.sizes.push(size);
                    water.open.push(open);
                }
            }
        }
        water
    }

    /// Ends the stroke. Returns `true` if the stroke changed the heightmap or
    /// its rock.
    pub fn end_stroke(&mut self) -> bool {
        self.stroke_rivers = None;
        self.inlet_near = InletNear::default();
        self.shore = shore::ShoreCache::default();
        let Some(mut saved) = self.stroke.take() else {
            return false;
        };
        self.change_rock(&saved);
        let rock = self.rock.as_ref();
        saved.rock = (saved.rock).filter(|old| !same_rock(old.as_ref(), rock));
        if let Some(old) = &saved.rock {
            saved.rock_bytes = step_bytes(old.as_ref(), rock);
        }
        let changed = !saved.tiles.is_empty() || saved.rock.is_some();
        if changed {
            self.push_undo(saved);
        }
        changed
    }

    /// Changes the rock by the rule of the stroke where the stroke changed
    /// the ground.
    fn change_rock(&mut self, saved: &Saved) {
        let before = saved.rock.as_ref().and_then(Option::as_ref);
        let Some(mut rock) = self.rock.clone() else {
            return;
        };
        if !same_rock(before, Some(&rock)) {
            return;
        }
        let header = rock.untouched();
        let mut keys: Vec<_> = if saved.base == self.base {
            saved
                .tiles
                .keys()
                .map(|&index| self.tile_key(index))
                .collect()
        } else {
            (0..self.tiles.len())
                .map(|index| self.tile_key(index))
                .collect()
        };
        keys.sort_unstable();
        rock.end_stroke(&keys, self.rock_rule, self.rock_seed, |key| {
            let index = self.key_index(key);
            let old = saved.tiles.get(&index).unwrap_or(&self.tiles[index]);
            [
                cell_ground(&header, key, old.as_deref(), saved.base, self.elevation()),
                self.rock_ground(&header, key),
            ]
        });
        self.rock = Some(rock);
    }

    /// The `cell_ground` of a tile with the cells of `rock`.
    pub(crate) fn rock_ground(&self, rock: &RockMap, key: (usize, usize, usize)) -> Vec<u16> {
        let levels = self.tiles[self.key_index(key)].as_deref();
        cell_ground(rock, key, levels, self.base, self.elevation())
    }

    /// Ends the stroke and puts back the tiles from before it. The undo and
    /// redo steps stay as they are.
    pub fn cancel_stroke(&mut self) {
        self.stroke_rivers = None;
        self.inlet_near = InletNear::default();
        self.shore = shore::ShoreCache::default();
        if let Some(mut saved) = self.stroke.take() {
            self.swap(&mut saved);
        }
    }

    /// Adds an undo step. The redo steps are no longer valid.
    pub(super) fn push_undo(&mut self, saved: Saved) {
        if !self.keep_steps {
            return;
        }
        self.redo.clear();
        self.undo.push_back(saved);
        self.trim();
    }

    /// Removes steps until the memory is inside the limit. The oldest undo
    /// steps go first. The redo steps go after them, and the next redo goes
    /// last.
    fn trim(&mut self) {
        let mut bytes = self.undo_memory_bytes();
        while bytes > self.undo_limit {
            let Some(step) = self.undo.pop_front().or_else(|| self.redo.pop_front()) else {
                break;
            };
            bytes -= step.bytes();
        }
    }

    /// The memory of the undo and redo steps, in bytes.
    pub fn undo_memory_bytes(&self) -> usize {
        self.undo.iter().chain(&self.redo).map(Saved::bytes).sum()
    }

    /// The limit of the memory of the undo and redo steps, in bytes.
    pub fn undo_memory_limit(&self) -> usize {
        self.undo_limit
    }

    /// With `false`, the heightmap keeps no undo and redo steps, and the
    /// steps that it has go. Use this if a project file keeps the steps. A
    /// stroke can still be cancelled.
    pub fn set_undo_steps(&mut self, keep: bool) {
        self.keep_steps = keep;
        if !keep {
            self.undo.clear();
            self.redo.clear();
        }
    }

    /// Sets the limit of the memory of the undo and redo steps. A step that
    /// is larger than the limit is not kept.
    pub fn set_undo_memory_limit(&mut self, bytes: usize) {
        self.undo_limit = bytes;
        self.trim();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Puts back the tiles from before the last stroke.
    pub fn undo(&mut self) -> bool {
        let Some(mut step) = self.undo.pop_back() else {
            return false;
        };
        self.swap(&mut step);
        self.redo.push_back(step);
        self.trim();
        true
    }

    /// Puts back the tiles from after the last stroke that `undo` took away.
    pub fn redo(&mut self) -> bool {
        let Some(mut step) = self.redo.pop_back() else {
            return false;
        };
        self.swap(&mut step);
        self.undo.push_back(step);
        self.trim();
        true
    }

    /// Exchanges the base level, the tiles, and the rock of a step with the
    /// heightmap.
    fn swap(&mut self, step: &mut Saved) {
        if let Some(rock) = &mut step.rock {
            std::mem::swap(&mut self.rock, rock);
        }
        if step.base != self.base {
            std::mem::swap(&mut self.base, &mut step.base);
            self.mark_all_dirty();
            self.reset = true;
            self.changed_all = true;
        }
        for (&index, tile) in &mut step.tiles {
            std::mem::swap(&mut self.tiles[index], tile);
            self.changed.insert(index);
            let (face, rect) = self.tile_rect(index);
            self.mark_dirty(face, rect);
        }
    }
}
