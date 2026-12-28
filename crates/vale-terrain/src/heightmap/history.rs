//! The strokes of the heightmap, and its undo and redo steps.

use super::*;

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

    /// Lifts the land that the open stroke took below sea level, where that
    /// new water does not join water from before the stroke, to sea level.
    /// Water from before the stroke is each texel below sea level at the
    /// start of the stroke that is still below it, and new water joins it
    /// along a chain of texels below sea level, each next to the one before
    /// it along a row or a column. The search runs on the tiles that the
    /// stroke changed and the tiles next to them. A lifted texel ends at or
    /// below its level at the start of the stroke, so it stays inside the
    /// limits of the stroke. Returns the rectangles that changed. Outside a
    /// stroke, nothing changes.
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
        // The water from before the stroke, then each texel below sea level
        // that it reaches.
        let mut reached = vec![false; region.len() * t * t];
        let mut queue = Vec::new();
        for (slot, &index) in region.iter().enumerate() {
            let (face, rect) = self.tile_rect(index);
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let offset = self.offset(x, y);
                    if start(index, offset) < sea && now(index, offset) < sea {
                        reached[slot * t * t + offset] = true;
                        queue.push((face, x, y));
                    }
                }
            }
        }
        while let Some((face, x, y)) = queue.pop() {
            let (x, y) = (x as i64, y as i64);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (f, nx, ny) = self.neighbor(face, x + dx, y + dy);
                let index = self.tile_index(f, nx, ny);
                let Some(&slot) = slots.get(&index) else {
                    continue;
                };
                let offset = self.offset(nx, ny);
                let at = slot * t * t + offset;
                if !reached[at] && now(index, offset) < sea {
                    reached[at] = true;
                    queue.push((f, nx, ny));
                }
            }
        }
        // Only a changed tile can have land that went below sea level.
        let mut lifts = Vec::new();
        for &index in &changed {
            let slot = slots[&index];
            let (face, rect) = self.tile_rect(index);
            let mut part: Option<TexelRect> = None;
            let mut offsets = Vec::new();
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let offset = self.offset(x, y);
                    let hole = now(index, offset) < sea
                        && start(index, offset) >= sea
                        && !reached[slot * t * t + offset];
                    if hole {
                        offsets.push(offset);
                        let one = TexelRect {
                            x0: x,
                            y0: y,
                            x1: x + 1,
                            y1: y + 1,
                        };
                        part = Some(part.map_or(one, |p| p.union(one)));
                    }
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
            for offset in offsets {
                texels[offset] = sea;
            }
            self.mark_dirty(face, part);
            rects.push((face, part));
        }
        rects
    }

    /// Ends the stroke. Returns `true` if the stroke changed the heightmap or
    /// its rock.
    pub fn end_stroke(&mut self) -> bool {
        self.stroke_rivers = None;
        self.inlet_near = InletNear::default();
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
