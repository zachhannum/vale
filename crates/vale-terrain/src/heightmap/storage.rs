//! The tiles of the heightmap, the dirty marks, and the reads and writes of texels.

use super::*;

impl Heightmap {
    /// Makes a heightmap with `n` by `n` texels on each face, all at `level`.
    /// It starts with all faces dirty.
    pub fn new(n: usize, level: u16) -> Heightmap {
        Heightmap::with_tile_size(n, TILE_SIZE, level)
    }

    /// Makes a heightmap with tiles of `tile` by `tile` texels.
    pub fn with_tile_size(n: usize, tile: usize, level: u16) -> Heightmap {
        assert!(n > 0 && tile > 0, "the sizes must not be zero");
        let per_side = n.div_ceil(tile);
        let mut map = Heightmap {
            n,
            tile,
            per_side,
            base: level,
            tiles: (0..FACES * per_side * per_side).map(|_| None).collect(),
            flat: (0..n)
                .map(|i| unwarp((i as f64 + 0.5) / n as f64 * 2.0 - 1.0))
                .collect(),
            dirty: [None; FACES],
            dirty_parts: no_parts(),
            reset: true,
            stroke: None,
            rock_rule: RockRule::default(),
            rock_seed: (0, 0.0),
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            undo_limit: UNDO_MEMORY_LIMIT,
            keep_steps: true,
            changed: BTreeSet::new(),
            changed_all: false,
            channels: None,
            window: None,
            stroke_rivers: None,
            inlet_near: InletNear::default(),
            shore: shore::ShoreCache::default(),
            rock: None,
            saved_rock: None,
            bands: Bands::default(),
        };
        map.mark_all_dirty();
        map
    }

    /// A copy that shares the tiles. It has no undo steps and no dirty
    /// state. A later change to one of the two copies a tile at its first
    /// write, and the other keeps its levels.
    pub fn snapshot(&self) -> Heightmap {
        Heightmap {
            n: self.n,
            tile: self.tile,
            per_side: self.per_side,
            base: self.base,
            tiles: self.tiles.clone(),
            flat: self.flat.clone(),
            dirty: [None; FACES],
            dirty_parts: no_parts(),
            reset: false,
            stroke: None,
            rock_rule: RockRule::default(),
            rock_seed: (0, 0.0),
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            undo_limit: self.undo_limit,
            keep_steps: self.keep_steps,
            changed: BTreeSet::new(),
            changed_all: false,
            channels: self.channels.clone(),
            window: self.window.clone(),
            stroke_rivers: None,
            inlet_near: InletNear::default(),
            shore: shore::ShoreCache::default(),
            rock: self.rock.clone(),
            saved_rock: self.rock.clone(),
            bands: self.bands.clone(),
        }
    }

    /// True if the two maps share each tile, as a map and its snapshot do
    /// until one of them changes.
    pub fn same_tiles(&self, other: &Heightmap) -> bool {
        let same = |a: &Option<Tile>, b: &Option<Tile>| match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        self.n == other.n
            && self.base == other.base
            && self.tiles.len() == other.tiles.len()
            && self.tiles.iter().zip(&other.tiles).all(|(a, b)| same(a, b))
    }

    pub fn face_size(&self) -> usize {
        self.n
    }

    /// The level of each texel in a tile that has no memory.
    pub fn base(&self) -> u16 {
        self.base
    }

    /// The elevation range. The bands hold it.
    pub fn elevation(&self) -> Elevation {
        Elevation {
            min: self.bands.min(),
            max: self.bands.max(),
        }
    }

    /// Sets the rivers that the carve mode and the ridge mode follow, and the
    /// fill levels of the deposit mode. With `None`, no river is near each
    /// place, and the deposit mode changes nothing.
    pub fn set_channels(&mut self, channels: Option<Arc<ChannelMap>>) {
        self.channels = channels;
    }

    pub fn channels(&self) -> Option<&Arc<ChannelMap>> {
        self.channels.as_ref()
    }

    /// Sets the window of small rivers. The carve mode, the ridge mode, and
    /// the deposit mode follow it on the ground that `Window::covers`, and the channel map on
    /// the other ground.
    pub fn set_window(&mut self, window: Option<Arc<ChannelWindow>>) {
        self.window = window;
    }

    pub fn window(&self) -> Option<&Arc<ChannelWindow>> {
        self.window.as_ref()
    }

    /// The rock layers under the ground. `None`: they are off.
    pub fn rock(&self) -> Option<&RockMap> {
        self.rock.as_ref()
    }

    /// Sets the rock layers. In a stroke, the undo step of the stroke holds
    /// the change.
    pub fn set_rock(&mut self, rock: Option<RockMap>) {
        if let Some(rock) = &rock {
            assert_eq!(rock.face_size(), self.n, "the face size of the rock");
            assert_eq!(self.tile, TILE_SIZE, "the tile size of the rock");
        }
        self.rock = rock;
    }

    /// Sets the rock from a saved copy. The call makes no undo step, and it
    /// does not mark the rock for a save.
    pub fn load_rock(&mut self, rock: Option<RockMap>) {
        self.set_rock(rock);
        self.saved_rock = self.rock.clone();
    }

    /// Turns the rock on or off, and sets its types and the size of its
    /// cells, from a saved copy, as `load_rock` does. `header` gives them,
    /// and its tiles have no effect. The rock of the heightmap stays. If the
    /// size of a cell changes, all the rock is plain.
    pub fn load_rock_header(&mut self, header: Option<&RockMap>) {
        for rock in [&mut self.rock, &mut self.saved_rock] {
            let old = rock.take();
            *rock = header.map(|header| match old {
                Some(old) => old.with_header(header),
                None => header.untouched(),
            });
        }
    }

    /// Sets the compressed rock of a tile from a saved copy, as `load_rock`
    /// does. Returns false, and changes nothing, if the rock is off or if the
    /// key or the header is wrong.
    pub fn load_rock_tile(&mut self, key: (usize, usize, usize), blob: Option<Arc<[u8]>>) -> bool {
        let same = same_rock(self.rock.as_ref(), self.saved_rock.as_ref());
        let Some(rock) = &mut self.rock else {
            return false;
        };
        if same {
            // With one owner, the load does not copy the list of tiles.
            self.saved_rock = None;
            let loaded = rock.load_tile(key, blob);
            self.saved_rock = self.rock.clone();
            return loaded;
        }
        let saved = self.saved_rock.as_mut();
        rock.load_tile(key, blob.clone()) && saved.is_none_or(|rock| rock.load_tile(key, blob))
    }

    /// The tiles whose rock changed after the last `clear_changes`: the face,
    /// the column, and the row. If the size of the cells changed or the rock
    /// is off, they include each tile of the saved copy with rock.
    pub fn changed_rock(&self) -> Vec<(usize, usize, usize)> {
        match (&self.rock, &self.saved_rock) {
            (Some(new), Some(old)) => new.changed_tiles(old),
            (Some(rock), None) | (None, Some(rock)) => rock.tiles(),
            (None, None) => Vec::new(),
        }
    }

    /// The face and the texels of each tile that holds memory.
    pub fn allocated_rects(&self) -> impl Iterator<Item = (usize, TexelRect)> + '_ {
        self.tiles
            .iter()
            .enumerate()
            .filter(|(_, tile)| tile.is_some())
            .map(|(index, _)| self.tile_rect(index))
    }

    /// The index of each tile that holds memory.
    pub fn allocated(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.tiles.len()).filter(|&index| self.tiles[index].is_some())
    }

    /// The side of a tile, in texels.
    pub fn tile_size(&self) -> usize {
        self.tile
    }

    /// The face, the column, and the row of a tile.
    pub fn tile_key(&self, index: usize) -> (usize, usize, usize) {
        let side = self.per_side;
        (index / (side * side), index % side, index / side % side)
    }

    /// The index of the tile with a key of `tile_key`.
    pub(super) fn key_index(&self, (face, column, row): (usize, usize, usize)) -> usize {
        (face * self.per_side + row) * self.per_side + column
    }

    /// The texels of a tile, row by row. A tile at the far side of a face
    /// can go past the face, and those texels have the base level. `None`: the
    /// tile holds no memory.
    pub fn tile(&self, index: usize) -> Option<&[u16]> {
        self.tiles[index].as_deref()
    }

    /// The texels of a tile as `tile` gives them, in memory that the
    /// heightmap shares. A later change copies the tile first.
    pub fn shared_tile(&self, index: usize) -> Option<Arc<[u16]>> {
        self.tiles[index].clone()
    }

    /// Sets the texels of one tile from a saved copy. The call makes no undo
    /// step, and it does not mark the tile for a save.
    pub fn load_tile(&mut self, face: usize, column: usize, row: usize, data: &[u16]) {
        assert!(
            face < FACES && column < self.per_side && row < self.per_side,
            "the tile key"
        );
        assert_eq!(data.len(), self.tile * self.tile, "the data size");
        let index = self.key_index((face, column, row));
        self.tiles[index] = Some(data.into());
        let (face, rect) = self.tile_rect(index);
        self.mark_dirty(face, rect);
    }

    /// Frees one tile, so that its texels have the base level. As with
    /// `load_tile`, the call makes no undo step and no mark for a save.
    pub fn clear_tile(&mut self, face: usize, column: usize, row: usize) {
        assert!(
            face < FACES && column < self.per_side && row < self.per_side,
            "the tile key"
        );
        let index = self.key_index((face, column, row));
        if self.tiles[index].take().is_some() {
            let (face, rect) = self.tile_rect(index);
            self.mark_dirty(face, rect);
        }
    }

    /// Sets the base level from a saved copy. The call makes no undo step,
    /// and it does not mark the heightmap for a save.
    pub fn load_base(&mut self, level: u16) {
        if self.base != level {
            self.base = level;
            self.mark_all_dirty();
            self.reset = true;
        }
    }

    /// True if the texels or the rock changed after the last `clear_changes`.
    pub fn has_changes(&self) -> bool {
        self.changed_all
            || !self.changed.is_empty()
            || !same_rock(self.rock.as_ref(), self.saved_rock.as_ref())
    }

    /// True if the base level changed after the last `clear_changes`. A saved
    /// copy then needs each tile again.
    pub fn changed_all(&self) -> bool {
        self.changed_all
    }

    /// The index of each tile that changed after the last `clear_changes`. A
    /// tile that lost its memory is one of them.
    pub fn changed(&self) -> impl Iterator<Item = usize> + '_ {
        self.changed.iter().copied()
    }

    /// Call this after a save of the changed tiles.
    pub fn clear_changes(&mut self) {
        self.changed.clear();
        self.changed_all = false;
        self.saved_rock = self.rock.clone();
    }

    /// The number of tiles that hold memory.
    pub fn allocated_tiles(&self) -> usize {
        self.tiles.iter().flatten().count()
    }

    /// The memory of the texels, in bytes. The undo and redo steps are not
    /// included.
    pub fn memory_bytes(&self) -> usize {
        self.allocated_tiles() * self.tile * self.tile * size_of::<u16>()
    }

    pub(super) fn tile_index(&self, face: usize, x: usize, y: usize) -> usize {
        (face * self.per_side + y / self.tile) * self.per_side + x / self.tile
    }

    pub(super) fn offset(&self, x: usize, y: usize) -> usize {
        (y % self.tile) * self.tile + x % self.tile
    }

    /// The texels of one tile, clipped to the face.
    pub(super) fn tile_rect(&self, index: usize) -> (usize, TexelRect) {
        let (tx, ty) = (index % self.per_side, index / self.per_side % self.per_side);
        let rect = TexelRect {
            x0: tx * self.tile,
            y0: ty * self.tile,
            x1: ((tx + 1) * self.tile).min(self.n),
            y1: ((ty + 1) * self.tile).min(self.n),
        };
        (index / (self.per_side * self.per_side), rect)
    }

    pub(crate) fn mark_dirty(&mut self, face: usize, rect: TexelRect) {
        self.dirty[face] = Some(match self.dirty[face] {
            Some(d) => d.union(rect),
            None => rect,
        });
        let Some(parts) = &mut self.dirty_parts[face] else {
            return;
        };
        // A rectangle that goes on from the last one in its row joins it.
        let len = parts.len();
        match parts.last_mut() {
            Some(last) if (last.y0, last.y1, last.x1) == (rect.y0, rect.y1, rect.x0) => {
                last.x1 = rect.x1;
            }
            _ if len < MAX_DIRTY_PARTS => parts.push(rect),
            _ => self.dirty_parts[face] = None,
        }
    }

    pub(super) fn mark_all_dirty(&mut self) {
        let all = TexelRect {
            x0: 0,
            y0: 0,
            x1: self.n,
            y1: self.n,
        };
        self.dirty = [Some(all); FACES];
        self.dirty_parts = [const { None }; FACES];
    }

    /// Marks each texel for a new upload, so the next `take_reset` is `true`.
    pub fn mark_reset(&mut self) {
        self.mark_all_dirty();
        self.reset = true;
    }

    /// Takes the rectangle of changed texels of each face.
    pub fn take_dirty(&mut self) -> [Option<TexelRect>; FACES] {
        self.dirty_parts = no_parts();
        std::mem::take(&mut self.dirty)
    }

    /// Takes the changed texels as rectangles with their faces. A face with
    /// a few changed rectangles, for example the tiles of an undo, gives
    /// each of them. A face with many gives the rectangle around them.
    pub fn take_dirty_parts(&mut self) -> Vec<(usize, TexelRect)> {
        let parts = std::mem::replace(&mut self.dirty_parts, no_parts());
        let dirty = std::mem::take(&mut self.dirty).into_iter().zip(parts);
        let faces = dirty.enumerate().filter_map(|(face, (rect, parts))| {
            let rects = match parts.filter(|parts| !parts.is_empty()) {
                Some(parts) => parts,
                None => vec![rect?],
            };
            Some(rects.into_iter().map(move |rect| (face, rect)))
        });
        faces.flatten().collect()
    }

    /// Returns `true` one time after the base level or the full set of tiles
    /// changed. A new heightmap, `fill`, the undo or the redo of a `fill`, and
    /// `mark_reset` do this. A reader then needs the base level and each tile
    /// again, so the call also clears the changed rectangles.
    pub fn take_reset(&mut self) -> bool {
        if self.reset {
            self.dirty = [None; FACES];
            self.dirty_parts = no_parts();
        }
        std::mem::take(&mut self.reset)
    }

    /// Sets all texels to `level`, frees all tiles, and makes all the rock
    /// plain.
    pub fn fill(&mut self, level: u16) {
        let mut saved = Saved {
            base: self.base,
            tiles: HashMap::new(),
            rock: None,
            rock_bytes: 0,
        };
        if let Some(rock) = self.rock.take_if(|rock| !rock.is_empty()) {
            saved.rock_bytes = rock.memory_bytes();
            self.rock = Some(rock.untouched());
            saved.rock = Some(Some(rock));
        }
        for (index, tile) in self.tiles.iter_mut().enumerate() {
            if tile.is_some() {
                saved.tiles.insert(index, tile.take());
                self.changed.insert(index);
            }
        }
        self.stroke = None;
        if saved.base != level || !saved.tiles.is_empty() || saved.rock.is_some() {
            self.changed_all |= saved.base != level;
            self.base = level;
            self.push_undo(saved);
            self.mark_all_dirty();
            self.reset = true;
        }
    }

    /// Sets the elevation range, and the color stops follow it. Each tile
    /// with memory and the base level take their new levels from the mode,
    /// and the changed tiles are marked as changed and dirty. A tile with no
    /// memory stays so. The rock gets the thickness of the new land: with
    /// `RangeMode::Keep` its top changes, and with `RangeMode::Stretch` all
    /// its layers scale.
    ///
    /// Call it on the full heightmap and not during a stroke. The undo and
    /// redo steps go, because their levels are in the old range. A snapshot
    /// keeps the old levels.
    ///
    /// Returns `None` and changes nothing if the range is not valid. Else
    /// returns whether the levels changed.
    pub fn set_range(&mut self, elevation: Elevation, mode: RangeMode) -> Option<bool> {
        if !elevation.is_valid() {
            return None;
        }
        let old = self.elevation();
        let bands = match mode {
            RangeMode::Keep => self.bands.with_range_kept(elevation.min, elevation.max),
            RangeMode::Stretch => self
                .bands
                .with_range_stretched(elevation.min, elevation.max),
        }?;
        self.bands = bands;
        self.stroke = None;
        self.undo.clear();
        self.redo.clear();
        if old == elevation {
            return Some(false);
        }
        let table = range_levels(old, elevation, mode);
        if let Some(mut rock) = self.rock.take() {
            let header = rock.untouched();
            rock.set_range(mode, |key| {
                let levels = self.tiles[self.key_index(key)].as_deref();
                let new = |&l: &u16| table[usize::from(l)];
                let changed: Option<Vec<u16>> = levels.map(|l| l.iter().map(new).collect());
                let base = new(&self.base);
                [
                    cell_ground(&header, key, levels, self.base, old),
                    cell_ground(&header, key, changed.as_deref(), base, elevation),
                ]
            });
            self.rock = Some(rock);
        }
        let mut changed = false;
        let base = table[usize::from(self.base)];
        if base != self.base {
            self.base = base;
            self.changed_all = true;
            changed = true;
        }
        for index in 0..self.tiles.len() {
            let Some(tile) = &mut self.tiles[index] else {
                continue;
            };
            let mut tile_changed = false;
            for level in Arc::make_mut(tile).iter_mut() {
                let new = table[usize::from(*level)];
                tile_changed |= new != *level;
                *level = new;
            }
            if tile_changed {
                self.changed.insert(index);
                changed = true;
            }
        }
        if changed {
            self.mark_all_dirty();
            self.reset = true;
        }
        Some(changed)
    }

    /// Gives each level the level at its index in `table`, which has 65,536
    /// entries. The base level and each tile with memory change. Inside a
    /// stroke, the stroke saves the old tiles. Returns whether a level
    /// changed.
    pub fn map_levels(&mut self, table: &[u16]) -> bool {
        assert_eq!(table.len(), 1 << 16, "a level table has 65,536 entries");
        let mut changed = false;
        let base = table[usize::from(self.base)];
        if base != self.base {
            self.base = base;
            self.changed_all = true;
            changed = true;
        }
        for index in 0..self.tiles.len() {
            let tile = &self.tiles[index];
            let Some(levels) = tile else {
                continue;
            };
            if levels.iter().all(|&l| table[usize::from(l)] == l) {
                continue;
            }
            save_tile(&mut self.stroke, &mut self.changed, index, tile);
            let tile = self.tiles[index].as_mut().expect("the tile has memory");
            for level in Arc::make_mut(tile).iter_mut() {
                *level = table[usize::from(*level)];
            }
            changed = true;
        }
        if changed {
            self.mark_all_dirty();
            self.reset = true;
        }
        changed
    }

    /// The texel index for an equal-angle coordinate.
    pub(super) fn index(&self, s: f64) -> usize {
        texel_index(self.n, s)
    }

    pub(crate) fn texel(&self, face: usize, x: usize, y: usize) -> u16 {
        match &self.tiles[self.tile_index(face, x, y)] {
            Some(tile) => tile[self.offset(x, y)],
            None => self.base,
        }
    }

    /// The face and the texel that hold a direction.
    pub fn texel_of(&self, d: V3) -> (usize, usize, usize) {
        let (face, a, b) = face_of(d);
        (face, self.index(warp(a)), self.index(warp(b)))
    }

    /// The level at a direction, from the nearest texel.
    pub fn sample(&self, d: V3) -> u16 {
        let (face, x, y) = self.texel_of(d);
        self.texel(face, x, y)
    }

    /// The height at a direction in meters, between the four nearest texels.
    pub fn meters_between(&self, d: V3) -> f64 {
        let (face, a, b) = face_of(d);
        let place = |a: f64| (warp(a) + 1.0) * 0.5 * self.n as f64 - 0.5;
        let (x, y) = (place(a), place(b));
        let (left, top) = (x.floor(), y.floor());
        let (u, v) = (x - left, y - top);
        let at = |i: i64, j: i64| {
            let level = self.get(face, left as i64 + i, top as i64 + j);
            self.elevation().meters(level)
        };
        let row = |j: i64| at(0, j) * (1.0 - u) + at(1, j) * u;
        row(0) * (1.0 - v) + row(1) * v
    }

    /// The level of a texel. `x` and `y` can be outside the face by less than
    /// half the face size. The texel grid then continues past the face edge,
    /// and the read gets the nearest texel of the face that is there.
    pub fn get(&self, face: usize, x: i64, y: i64) -> u16 {
        let n = self.n as i64;
        if (0..n).contains(&x) && (0..n).contains(&y) {
            return self.texel(face, x as usize, y as usize);
        }
        let flat =
            |i: i64| unwarp(((i as f64 + 0.5) / self.n as f64 * 2.0 - 1.0).clamp(-1.99, 1.99));
        self.sample(face_dir(face, flat(x), flat(y)))
    }

    /// Sets the level of one texel.
    pub fn set(&mut self, face: usize, x: usize, y: usize, level: u16) {
        if self.texel(face, x, y) == level {
            return;
        }
        let (index, offset) = (self.tile_index(face, x, y), self.offset(x, y));
        let (len, base) = (self.tile * self.tile, self.base);
        let tile = &mut self.tiles[index];
        save_tile(&mut self.stroke, &mut self.changed, index, tile);
        Arc::make_mut(tile.get_or_insert_with(|| vec![base; len].into()))[offset] = level;
        self.mark_dirty(
            face,
            TexelRect {
                x0: x,
                y0: y,
                x1: x + 1,
                y1: y + 1,
            },
        );
    }

    /// Adds the texels of a rectangle to `out`, row by row.
    pub fn read_rect(&self, face: usize, rect: TexelRect, out: &mut Vec<u16>) {
        for y in rect.y0..rect.y1 {
            let mut x = rect.x0;
            while x < rect.x1 {
                let end = ((x / self.tile + 1) * self.tile).min(rect.x1);
                match &self.tiles[self.tile_index(face, x, y)] {
                    Some(tile) => {
                        let offset = self.offset(x, y);
                        out.extend_from_slice(&tile[offset..offset + end - x]);
                    }
                    None => out.resize(out.len() + end - x, self.base),
                }
                x = end;
            }
        }
    }

    /// The texels of the face under a rectangle of reduced texels.
    fn reduced_source(&self, rect: TexelRect, factor: usize) -> TexelRect {
        assert!(factor.is_power_of_two(), "the factor is a power of two");
        let size = self.n.div_ceil(factor);
        assert!(rect.x1 <= size && rect.y1 <= size, "the rectangle");
        TexelRect {
            x0: rect.x0 * factor,
            y0: rect.y0 * factor,
            x1: (rect.x1 * factor).min(self.n),
            y1: (rect.y1 * factor).min(self.n),
        }
    }

    /// True if no tile under a rectangle of reduced texels holds memory. Each
    /// reduced texel then has the base level. `rect` is in reduced texels, as
    /// in `read_reduced`.
    pub fn reduced_is_base(&self, face: usize, rect: TexelRect, factor: usize) -> bool {
        let source = self.reduced_source(rect, factor);
        let t = self.tile;
        (source.y0 / t..source.y1.div_ceil(t)).all(|ty| {
            (source.x0 / t..source.x1.div_ceil(t))
                .all(|tx| self.tiles[(face * self.per_side + ty) * self.per_side + tx].is_none())
        })
    }

    /// Adds the reduced texels of a rectangle to `out`, row by row. A reduced
    /// texel is the rounded mean of `factor` by `factor` texels, and a face
    /// has `face_size().div_ceil(factor)` of them along one side. `rect` is
    /// in reduced texels. `factor` is a power of two, and 1 gives the texels
    /// of `read_rect`.
    ///
    /// A reduced texel at the far side of a face can go past the face. It is
    /// the mean of its texels on the face.
    pub fn read_reduced(&self, face: usize, rect: TexelRect, factor: usize, out: &mut Vec<u16>) {
        if factor == 1 {
            return self.read_rect(face, rect, out);
        }
        let source = self.reduced_source(rect, factor);
        let (width, t) = (rect.x1 - rect.x0, self.tile);
        let start = out.len();
        out.resize(start + width * (rect.y1 - rect.y0), self.base);
        // The mean of the texels of the face in one block.
        let mean = |x: usize, y: usize, level: &dyn Fn(usize, usize) -> u16| {
            let (x0, x1) = (x * factor, ((x + 1) * factor).min(self.n));
            let (y0, y1) = (y * factor, ((y + 1) * factor).min(self.n));
            let mut sum = 0u64;
            for sy in y0..y1 {
                sum += (x0..x1).map(|sx| u64::from(level(sx, sy))).sum::<u64>();
            }
            let count = ((x1 - x0) * (y1 - y0)) as u64;
            ((sum + count / 2) / count) as u16
        };
        if !t.is_multiple_of(factor) {
            // A block can have texels in more than one tile.
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    out[start + (y - rect.y0) * width + x - rect.x0] =
                        mean(x, y, &|sx, sy| self.texel(face, sx, sy));
                }
            }
            return;
        }
        // Each block is in one tile. A tile with no memory keeps the base
        // level in `out`.
        let per_tile = t / factor;
        for ty in source.y0 / t..source.y1.div_ceil(t) {
            for tx in source.x0 / t..source.x1.div_ceil(t) {
                let index = (face * self.per_side + ty) * self.per_side + tx;
                let Some(tile) = &self.tiles[index] else {
                    continue;
                };
                let level = |sx: usize, sy: usize| tile[(sy - ty * t) * t + sx - tx * t];
                for y in rect.y0.max(ty * per_tile)..rect.y1.min((ty + 1) * per_tile) {
                    for x in rect.x0.max(tx * per_tile)..rect.x1.min((tx + 1) * per_tile) {
                        out[start + (y - rect.y0) * width + x - rect.x0] = mean(x, y, &level);
                    }
                }
            }
        }
    }

    /// Writes the texels of a rectangle, row by row. The texels come from a
    /// copy of the heightmap that is already up to date, so the call marks
    /// nothing as changed. A tile with no changed texel takes no memory.
    pub fn store_rect(&mut self, face: usize, rect: TexelRect, data: &[u16]) {
        self.store_rect_in(face, rect, data, None);
    }

    /// `store_rect`, and returns the parts of `rect` in the tiles that
    /// changed.
    pub fn store_rect_changed(
        &mut self,
        face: usize,
        rect: TexelRect,
        data: &[u16],
    ) -> Vec<TexelRect> {
        let mut changed = Vec::new();
        self.store_rect_in(face, rect, data, Some(&mut changed));
        changed
    }

    fn store_rect_in(
        &mut self,
        face: usize,
        rect: TexelRect,
        data: &[u16],
        mut changed: Option<&mut Vec<TexelRect>>,
    ) {
        let (t, base) = (self.tile, self.base);
        let width = rect.x1 - rect.x0;
        assert_eq!(data.len(), width * (rect.y1 - rect.y0), "the data size");
        if data.is_empty() {
            return;
        }
        for ty in rect.y0 / t..=(rect.y1 - 1) / t {
            for tx in rect.x0 / t..=(rect.x1 - 1) / t {
                let index = (face * self.per_side + ty) * self.per_side + tx;
                let (x0, x1) = (rect.x0.max(tx * t), rect.x1.min((tx + 1) * t));
                let (y0, y1) = (rect.y0.max(ty * t), rect.y1.min((ty + 1) * t));
                // The row of `data` and the row of the tile, for each `y`.
                let rows = (y0..y1).map(|y| {
                    let from = (y - rect.y0) * width + (x0 - rect.x0);
                    let to = (y - ty * t) * t + (x0 - tx * t);
                    (&data[from..from + x1 - x0], to..to + x1 - x0)
                });
                let tile = &mut self.tiles[index];
                let same = rows.clone().all(|(new, to)| match tile.as_deref() {
                    Some(tile) => tile[to] == *new,
                    None => new.iter().all(|&level| level == base),
                });
                if same {
                    continue;
                }
                save_tile(&mut self.stroke, &mut self.changed, index, tile);
                let tile = Arc::make_mut(tile.get_or_insert_with(|| vec![base; t * t].into()));
                for (new, to) in rows {
                    tile[to].copy_from_slice(new);
                }
                if let Some(changed) = changed.as_deref_mut() {
                    // A part that goes on from the last one in its row
                    // joins it.
                    match changed.last_mut() {
                        Some(last) if (last.y0, last.y1, last.x1) == (y0, y1, x0) => last.x1 = x1,
                        _ => changed.push(TexelRect { x0, y0, x1, y1 }),
                    }
                }
            }
        }
    }

    /// Replaces one whole face, row by row, and marks it as changed. In a
    /// stroke, the old tiles go into the undo entry.
    pub fn store_face(&mut self, face: usize, levels: &[u16]) {
        self.store_rows(face, 0, levels);
    }

    /// Replaces whole rows of one face from row `y0`, and marks them as
    /// changed. `levels` holds the rows, one after the other. In a stroke,
    /// the old tiles go into the undo entry.
    pub fn store_rows(&mut self, face: usize, y0: usize, levels: &[u16]) {
        if levels.is_empty() {
            return;
        }
        let rect = TexelRect {
            x0: 0,
            y0,
            x1: self.n,
            y1: y0 + levels.len() / self.n,
        };
        self.store_rect(face, rect, levels);
        self.mark_dirty(face, rect);
    }

    /// The texels of a rectangle that can go past the face edges, row by row.
    pub(super) fn read_past_edges(
        &self,
        face: usize,
        x0: i64,
        y0: i64,
        w: usize,
        h: usize,
    ) -> Vec<u16> {
        let n = self.n as i64;
        let (x1, y1) = (x0 + w as i64, y0 + h as i64);
        // The part of each row that is on the face.
        let (xa, xb) = (x0.clamp(0, n), x1.clamp(0, n));
        let mut out = Vec::with_capacity(w * h);
        for y in y0..y1 {
            if !(0..n).contains(&y) || xa >= xb {
                out.extend((x0..x1).map(|x| self.get(face, x, y)));
                continue;
            }
            out.extend((x0..xa).map(|x| self.get(face, x, y)));
            let row = TexelRect {
                x0: xa as usize,
                y0: y as usize,
                x1: xb as usize,
                y1: y as usize + 1,
            };
            self.read_rect(face, row, &mut out);
            out.extend((xb..x1).map(|x| self.get(face, x, y)));
        }
        out
    }

    /// The highest texel of a rectangle that differs from the same texel of
    /// `other`, a map of the same size.
    pub fn highest_change(&self, other: &Heightmap, face: usize, rect: TexelRect) -> Option<u16> {
        assert_eq!((self.n, self.tile), (other.n, other.tile), "the size");
        if rect.x0 >= rect.x1 || rect.y0 >= rect.y1 {
            return None;
        }
        let t = self.tile;
        let (tx0, ty0) = (rect.x0 / t, rect.y0 / t);
        let (nx, ny) = ((rect.x1 - 1) / t + 1 - tx0, (rect.y1 - 1) / t + 1 - ty0);
        let highest = |k: usize| {
            let (tx, ty) = (tx0 + k % nx, ty0 + k / nx);
            let index = (face * self.per_side + ty) * self.per_side + tx;
            let (a, b) = (&self.tiles[index], &other.tiles[index]);
            // Two maps can share a tile.
            let same = match (a, b) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => self.base == other.base,
                _ => false,
            };
            if same {
                return None;
            }
            let (x0, x1) = (rect.x0.max(tx * t), rect.x1.min((tx + 1) * t));
            let (y0, y1) = (rect.y0.max(ty * t), rect.y1.min((ty + 1) * t));
            let level = |tile: &Option<Tile>, base: u16, x: usize, y: usize| match tile {
                Some(tile) => tile[(y - ty * t) * t + x - tx * t],
                None => base,
            };
            (y0..y1)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .filter_map(|(x, y)| {
                    let level_here = level(a, self.base, x, y);
                    (level_here != level(b, other.base, x, y)).then_some(level_here)
                })
                .max()
        };
        crate::par::tasks(nx * ny, highest)
            .into_iter()
            .flatten()
            .max()
    }

    /// The direction of a texel center.
    pub fn texel_dir(&self, face: usize, x: usize, y: usize) -> V3 {
        face_dir(face, self.flat[x], self.flat[y])
    }

    /// The solid angle of one texel, in steradians.
    pub fn texel_solid_angle(&self, x: usize, y: usize) -> f64 {
        // d(flat)/d(index) at the texel center, then the flat-face area factor.
        let n = self.n as f64;
        let (fu, fv) = (self.flat[x], self.flat[y]);
        let step = |f: f64| (1.0 + f * f) * FRAC_PI_4 * 2.0 / n;
        step(fu) * step(fv) / (1.0 + fu * fu + fv * fv).powf(1.5)
    }
}
