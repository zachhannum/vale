//! The heightmap and the rock stacks of the prototype.

use super::*;
use crate::erode::RateAt;
use crate::par;
use crate::rock_stack::{
    FoldRock, ROCK_STACK_CELL, ROCK_STACK_HARDNESS, ROCK_STACK_SEA, RockStackStats, RockStacks,
    StackStroke, TileChange, TilePlace, hash_levels,
};

impl Heightmap {
    /// Turns the rock stacks on with a seed of the world, or off. They start
    /// as plain rock. A second call with the same seed changes nothing.
    pub fn set_rock_stack(&mut self, seed: Option<u64>) {
        if self.stacks.as_ref().map(|s| s.seed) != seed {
            self.stacks = seed.map(|seed| Box::new(RockStacks::new(seed, self.tiles.len())));
        }
    }

    /// True if the rock stacks are on.
    pub fn has_rock_stack(&self) -> bool {
        self.stacks.is_some()
    }

    /// Sets the least thickness in meters of the last layer of a cell before a
    /// stroke starts new rock there. With 0, each stroke brings new rock.
    pub fn set_rock_stack_min_layer(&mut self, meters: f64) {
        if let Some(stacks) = &mut self.stacks {
            stacks.min_layer = meters.clamp(0.0, 10_000.0) as u16;
        }
    }

    /// Starts a stroke of a brush mode, as `begin_stroke_with` does with the
    /// rule of the mode. With the rock stacks on, `seed` chooses the new rock of
    /// the stroke. After another start, a stroke brings only plain rock.
    pub fn begin_stroke_as(&mut self, mode: Mode, seed: u64) {
        self.begin_stroke_with(mode.rock_rule());
        if let Some(stacks) = &mut self.stacks {
            stacks.stroke = Some(StackStroke { mode, seed });
        }
    }

    /// The present stacks, for a folds stroke that brings new rock with `seed`.
    /// `None`: the stacks are off.
    pub fn fold_rock(&self, seed: u64) -> Option<FoldRock> {
        let stacks = self.stacks.as_ref()?;
        Some(FoldRock::new(stacks, seed, self.n, self.tile))
    }

    /// Gives the open stroke the rock of a folds stroke. The end of the stroke
    /// cuts it at the ground.
    pub fn set_fold_rock(&mut self, fold: FoldRock) {
        if let Some(stacks) = &mut self.stacks {
            stacks.fold = Some(fold);
        }
    }

    /// The pieces at a direction, from the top down: the type and the thickness
    /// in meters. A place with no pieces is plain rock.
    pub fn rock_stack_pieces_at(&self, dir: V3) -> Vec<(u8, u16)> {
        let (face, x, y) = self.texel_of(dir);
        let side = self.tile.div_ceil(ROCK_STACK_CELL);
        let cell = y % self.tile / ROCK_STACK_CELL * side + x % self.tile / ROCK_STACK_CELL;
        let index = self.tile_index(face, x, y);
        (self.stacks.as_ref()).map_or(Vec::new(), |s| s.pieces_of(index, cell))
    }

    /// The ground of each cell of a tile in whole meters. The sea is 0.
    fn stack_grounds(&self, index: usize, tile: Option<&[u16]>, base: u16) -> Vec<u16> {
        let (_, rect) = self.tile_rect(index);
        let (width, height) = (rect.x1 - rect.x0, rect.y1 - rect.y0);
        let elevation = self.elevation();
        let side = self.tile.div_ceil(ROCK_STACK_CELL);
        let mut out = Vec::with_capacity(side * side);
        for y in 0..side {
            for x in 0..side {
                let (mut sum, mut count) = (0u32, 0u32);
                for ty in y * ROCK_STACK_CELL..((y + 1) * ROCK_STACK_CELL).min(height) {
                    for tx in x * ROCK_STACK_CELL..((x + 1) * ROCK_STACK_CELL).min(width) {
                        sum += u32::from(tile.map_or(base, |tile| tile[ty * self.tile + tx]));
                        count += 1;
                    }
                }
                let mean = f64::from(sum) / f64::from(count.max(1));
                let meters = elevation.min + mean * elevation.meters_per_level();
                out.push(if count > 0 { meters.max(0.0) as u16 } else { 0 });
            }
        }
        out
    }

    fn stack_hash(&self, tile: Option<&[u16]>, base: u16) -> u64 {
        match tile {
            Some(tile) => hash_levels(tile),
            None => hash_levels(&vec![base; self.tile * self.tile]),
        }
    }

    /// Changes the stacks after a stroke.
    pub(super) fn end_stack_stroke(&mut self, saved: &Saved) {
        let Some(mut stacks) = self.stacks.take() else {
            return;
        };
        let mut list: Vec<usize> = if saved.base == self.base {
            saved.tiles.keys().copied().collect()
        } else {
            (0..self.tiles.len()).collect()
        };
        list.sort_unstable();
        let parts = par::tasks(list.len(), |k| {
            let index = list[k];
            let new = self.tiles[index].as_deref();
            let old = match saved.tiles.get(&index) {
                Some(tile) => tile.as_deref(),
                None => new,
            };
            let (face, rect) = self.tile_rect(index);
            let block = stacks.changed(&TileChange {
                index,
                place: TilePlace {
                    face,
                    x0: rect.x0,
                    y0: rect.y0,
                    n: self.n,
                    tile: self.tile,
                },
                old: self.stack_grounds(index, old, saved.base),
                new: self.stack_grounds(index, new, self.base),
            });
            let hashes = [(old, saved.base), (new, self.base)];
            (
                block,
                hashes.map(|(tile, base)| self.stack_hash(tile, base)),
            )
        });
        for (index, (block, [old, new])) in list.into_iter().zip(parts) {
            stacks.keep(index, old);
            stacks.blocks[index] = block;
            stacks.keep(index, new);
            stacks.dirty.insert(index);
        }
        stacks.stroke = None;
        stacks.fold = None;
        self.stacks = Some(stacks);
    }

    /// Makes all the rock plain after a fill, which `saved` can undo.
    pub(super) fn clear_stacks(&mut self, saved: &Saved) {
        let Some(mut stacks) = self.stacks.take() else {
            return;
        };
        let plain = self.stack_hash(None, self.base);
        for (&index, tile) in &saved.tiles {
            stacks.keep(index, self.stack_hash(tile.as_deref(), saved.base));
            stacks.blocks[index] = None;
            stacks.keep(index, plain);
        }
        stacks.stroke = None;
        stacks.dirty.extend(0..self.tiles.len());
        self.stacks = Some(stacks);
    }

    /// Finds the stacks of tiles whose heights came back from a saved state.
    pub(super) fn find_stacks(&mut self, tiles: impl IntoIterator<Item = usize>) {
        let Some(mut stacks) = self.stacks.take() else {
            return;
        };
        let mut plain = None;
        for index in tiles {
            let hash = match self.tiles[index].as_deref() {
                Some(tile) => hash_levels(tile),
                None => *plain.get_or_insert_with(|| self.stack_hash(None, self.base)),
            };
            stacks.find(index, hash);
        }
        self.stacks = Some(stacks);
    }

    /// The tiles without memory, whose heights follow the base level.
    pub(super) fn base_tiles(&self) -> Vec<usize> {
        let all = 0..self.tiles.len();
        all.filter(|&index| self.tiles[index].is_none()).collect()
    }

    /// The factor of the erosion rate at a direction and a height, for
    /// `Erosion::set_rate_at`. It keeps the present stacks. `None`: the stacks
    /// are off.
    pub fn rock_stack_rate(&self) -> Option<Arc<RateAt>> {
        let stacks = self.stacks.as_ref()?;
        Some(stacks.rate_at(self.n, self.tile))
    }

    /// The rock type at the surface of each cell of a tile, row by row, with
    /// `tile_size() / ROCK_STACK_CELL` cells on a side. A sea cell has
    /// `ROCK_STACK_SEA`. `None`: the stacks are off.
    pub fn rock_stack_types(&self, index: usize) -> Option<Vec<u8>> {
        let stacks = self.stacks.as_ref()?;
        let grounds = self.stack_grounds(index, self.tiles[index].as_deref(), self.base);
        let mut types = stacks.tops(index).unwrap_or(vec![0; grounds.len()]);
        for (kind, ground) in types.iter_mut().zip(grounds) {
            if ground == 0 {
                *kind = ROCK_STACK_SEA;
            }
        }
        Some(types)
    }

    /// The hardness at the surface of each cell of a tile, from 0 to 1. A sea
    /// cell has 0.
    pub fn rock_stack_hardness(&self, index: usize) -> Option<Vec<f32>> {
        let hard = |kind: u8| {
            ROCK_STACK_HARDNESS
                .get(usize::from(kind))
                .map_or(0.0, |&h| h as f32)
        };
        Some(
            self.rock_stack_types(index)?
                .into_iter()
                .map(hard)
                .collect(),
        )
    }

    /// The rock type at the surface at a direction. `None`: the stacks are
    /// off, or the place is sea.
    pub fn rock_stack_type_at(&self, dir: V3) -> Option<u8> {
        let stacks = self.stacks.as_ref()?;
        let (face, x, y) = self.texel_of(dir);
        if u32::from(self.texel(face, x, y)) < self.elevation().sea_level() {
            return None;
        }
        let side = self.tile.div_ceil(ROCK_STACK_CELL);
        let cell = y % self.tile / ROCK_STACK_CELL * side + x % self.tile / ROCK_STACK_CELL;
        Some(stacks.top_of(self.tile_index(face, x, y), cell))
    }

    /// The tiles whose stacks changed after the last call. After the switch to
    /// on, they are all the tiles.
    pub fn take_rock_stack_dirty(&mut self) -> Vec<usize> {
        let stacks = self.stacks.as_mut();
        stacks.map_or(Vec::new(), |s| {
            std::mem::take(&mut s.dirty).into_iter().collect()
        })
    }

    /// The size of the stacks. It reads all the cells.
    pub fn rock_stack_stats(&self) -> Option<RockStackStats> {
        self.stacks.as_ref().map(|s| s.stats())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: usize = 1024;

    fn world(seed: Option<u64>) -> Heightmap {
        let mut map = Heightmap::new(N, Elevation::default().level(-200.0));
        map.set_rock_stack(seed);
        map
    }

    /// Moves a disk on two tiles by a number of meters.
    fn stroke(map: &mut Heightmap, mode: Mode, seed: u64, up: f64) {
        map.begin_stroke_as(mode, seed);
        for y in 150..350 {
            for x in 150..350 {
                let far = (x as f64 - 250.0).hypot(y as f64 - 250.0) / 100.0;
                if far < 1.0 {
                    let m = map.elevation().meters(map.texel(0, x, y));
                    map.set(0, x, y, map.elevation().level(m + up * (1.0 - far * far)));
                }
            }
        }
        map.end_stroke();
    }

    fn blocks(map: &Heightmap) -> &Vec<Option<Arc<crate::rock_stack::Block>>> {
        &map.stacks.as_ref().unwrap().blocks
    }

    fn fits(map: &Heightmap) {
        let stacks = map.stacks.as_ref().unwrap();
        for index in 0..4 {
            let grounds = map.stack_grounds(index, map.tile(index), map.base);
            for (cell, ground) in grounds.into_iter().enumerate() {
                match stacks.thickness(index, cell) {
                    Some(thick) => assert_eq!(thick, ground, "tile {index}, cell {cell}"),
                    None => assert!(stacks.top_of(index, cell) == 0),
                }
            }
        }
    }

    #[test]
    fn a_stack_is_as_thick_as_the_land() {
        let mut map = world(Some(1));
        stroke(&mut map, Mode::Uplift, 1, 1500.0);
        fits(&map);
        let stats = map.rock_stack_stats().unwrap();
        assert!(stats.painted > 1000 && stats.mean_pieces >= 1.0);
        for k in 2..30 {
            stroke(&mut map, Mode::Range, k, 90.0);
        }
        fits(&map);
        stroke(&mut map, Mode::Erode, 40, -700.0);
        fits(&map);
        stroke(&mut map, Mode::Erode, 41, 50.0);
        fits(&map);
        stroke(&mut map, Mode::Lower, 42, -9000.0);
        stroke(&mut map, Mode::Paint, 43, 12000.0);
        fits(&map);
        assert_eq!(map.rock_stack_type_at(map.texel_dir(0, 250, 250)), Some(0));
        assert_eq!(map.rock_stack_type_at(map.texel_dir(0, 2, 2)), None);
    }

    /// Raise and Lower keep the rock at the surface, and Erode cuts it.
    #[test]
    fn raise_and_lower_move_the_rock() {
        let mut map = world(Some(1));
        stroke(&mut map, Mode::Raise, 1, 300.0);
        stroke(&mut map, Mode::Uplift, 2, 3000.0);
        let place = map.texel_dir(0, 250, 250);
        let top = map.rock_stack_type_at(place);
        for (k, mode, up) in [(3, Mode::Raise, 800.0), (4, Mode::Lower, -2500.0)] {
            stroke(&mut map, mode, k, up);
            fits(&map);
            assert_eq!(map.rock_stack_type_at(place), top, "{mode:?}");
        }
        let mut cut = false;
        for k in 5..10 {
            stroke(&mut map, Mode::Erode, k, -200.0);
            fits(&map);
            cut |= map.rock_stack_type_at(place) != top;
        }
        assert!(cut);
    }

    /// Only the modes that model land or the sea floor bring random rock.
    #[test]
    fn a_sculpt_stroke_brings_plain_rock() {
        let new_rock = |mode| {
            let mut map = world(Some(1));
            stroke(&mut map, Mode::Lower, 1, -9000.0);
            stroke(&mut map, mode, 2, 12000.0);
            fits(&map);
            map.rock_stack_type_at(map.texel_dir(0, 250, 250)).unwrap() > 0
        };
        for mode in [Mode::Raise, Mode::Paint, Mode::Noise, Mode::Coastline] {
            assert!(!new_rock(mode), "{mode:?}");
        }
        for mode in [Mode::Uplift, Mode::Range, Mode::Mountains, Mode::Hotspot] {
            assert!(new_rock(mode), "{mode:?}");
        }
    }

    #[test]
    fn undo_redo_and_a_load_bring_back_the_stacks() {
        let mut map = world(Some(1));
        let mut states = vec![(blocks(&map).clone(), map.snapshot())];
        for (k, mode, up) in [
            (1, Mode::Uplift, 1500.0),
            (2, Mode::Erode, -400.0),
            (3, Mode::Range, 800.0),
        ] {
            stroke(&mut map, mode, k, up);
            states.push((blocks(&map).clone(), map.snapshot()));
        }
        for k in (0..3).rev() {
            assert!(map.undo());
            assert!(*blocks(&map) == states[k].0);
        }
        for state in &states[1..] {
            assert!(map.redo());
            assert!(*blocks(&map) == state.0);
        }
        map.take_rock_stack_dirty();
        for k in [1, 0, 2, 3] {
            for index in 0..16 {
                let (face, column, row) = map.tile_key(index);
                match states[k].1.tile(index) {
                    Some(tile) => map.load_tile(face, column, row, tile),
                    None => map.clear_tile(face, column, row),
                }
            }
            assert!(*blocks(&map) == states[k].0, "state {k}");
        }
        assert!(!map.take_rock_stack_dirty().is_empty());
        map.begin_stroke_as(Mode::Uplift, 9);
        map.set(0, 200, 200, 0);
        map.cancel_stroke();
        assert!(*blocks(&map) == states[3].0);
    }

    #[test]
    fn equal_seeds_give_equal_stacks() {
        let of = |world_seed, seed| {
            let mut map = world(Some(world_seed));
            stroke(&mut map, Mode::Uplift, seed, 1500.0);
            blocks(&map).clone()
        };
        assert!(of(1, 1) == of(1, 1));
        assert!(of(1, 1) != of(1, 2));
        assert!(of(1, 1) != of(2, 1));
    }

    #[test]
    fn a_light_stroke_makes_the_last_layer_thicker() {
        let pieces = |least| {
            let mut map = world(Some(1));
            map.set_rock_stack_min_layer(least);
            stroke(&mut map, Mode::Uplift, 1, 400.0);
            for k in 2..12 {
                stroke(&mut map, Mode::Uplift, k, 40.0);
            }
            fits(&map);
            map.rock_stack_stats().unwrap().mean_pieces
        };
        assert!(pieces(300.0) < pieces(0.0));
    }

    #[test]
    fn no_stacks_change_nothing() {
        let (mut on, mut off) = (world(Some(1)), world(None));
        for map in [&mut on, &mut off] {
            stroke(map, Mode::Uplift, 1, 1500.0);
        }
        assert_eq!(on.tile(0), off.tile(0));
        assert!(!off.has_rock_stack() && off.rock_stack_rate().is_none());
        assert!(off.rock_stack_types(0).is_none() && off.take_rock_stack_dirty().is_empty());
        let rate = on.rock_stack_rate().unwrap();
        assert_eq!(rate(on.texel_dir(3, 500, 500), 100.0), 1.0);
        assert_ne!(rate(on.texel_dir(0, 250, 250), 1000.0), 1.0);
    }

    /// Gives the time of the end of a stroke on 100 tiles.
    #[test]
    #[ignore = "gives times only"]
    fn manual_time_of_the_end_of_a_stroke() {
        const N: usize = 8192;
        let mut map = Heightmap::new(N, Elevation::default().level(300.0));
        for on in [false, true] {
            map.set_rock_stack(on.then_some(1));
            for (k, (mode, up)) in [
                (Mode::Uplift, 1500.0),
                (Mode::Range, 300.0),
                (Mode::Uplift, 300.0),
                (Mode::Erode, -500.0),
            ]
            .into_iter()
            .enumerate()
            {
                map.begin_stroke_as(mode, k as u64);
                let e = map.elevation();
                for y in 2560..5120 {
                    for x in 2560..5120 {
                        let m = e.meters(map.texel(0, x, y));
                        let wave = 1.0 + 0.3 * (x as f64 / 90.0).sin() * (y as f64 / 70.0).cos();
                        map.set(0, x, y, e.level(m + up * wave));
                    }
                }
                let start = std::time::Instant::now();
                map.end_stroke();
                println!("stacks {on}, stroke {k}: {:?}", start.elapsed());
            }
        }
        println!("{:?}", map.rock_stack_stats());
        let start = std::time::Instant::now();
        let rate = map.rock_stack_rate().unwrap();
        println!("the rate: {:?}", start.elapsed());
        let start = std::time::Instant::now();
        let mut sum = 0.0;
        for i in 0..1 << 20 {
            let dir = map.texel_dir(0, 2600 + i % 1024 * 2, 2600 + i / 1024 * 2);
            sum += rate(dir, 900.0);
        }
        println!("2^20 reads of the rate: {:?} ({sum})", start.elapsed());
        let start = std::time::Instant::now();
        map.undo();
        println!("undo: {:?}", start.elapsed());
    }

    #[test]
    fn folds_bend_the_old_rock_and_the_new_rock() {
        use crate::cube::unwarp;
        use crate::{CoarseHeights, FoldsSpec, FoldsStroke, Limits};
        let mut map = world(Some(3));
        map.fill(map.elevation().level(400.0));
        stroke(&mut map, Mode::Uplift, 1, 1500.0);
        let old = blocks(&map).clone();
        let spec = FoldsSpec {
            radius: 60.0 * std::f64::consts::FRAC_PI_2 / N as f64,
            intensity: 0.6,
            length: 0.7,
            skew: 0.0,
            height_m: 900.0,
            fold_m: 600.0,
            erosion: 0.3,
            seed: 2,
            limits: Limits::default(),
            rain: Default::default(),
            channel: Default::default(),
        };
        let mut folds = FoldsStroke::new(spec, map.snapshot(), CoarseHeights::new(&map));
        folds.use_stacks(map.fold_rock(2));
        for k in 0..60 {
            let flat = |t: f64| unwarp(t / N as f64 * 2.0 - 1.0);
            folds.push(crate::cube::face_dir(
                0,
                flat(150.0 + 4.0 * f64::from(k)),
                flat(250.0),
            ));
        }
        folds.end();
        map.begin_stroke_as(Mode::Erode, 2);
        while let Some(parts) = folds.step() {
            for (face, rect, levels) in parts {
                map.store_rect(face, rect, &levels);
            }
        }
        map.set_fold_rock(folds.stacks().unwrap());
        map.end_stroke();
        fits(&map);
        let new = blocks(&map).clone();
        assert!(new != old);
        assert!(map.undo());
        assert_eq!(*blocks(&map), old);
        assert!(map.redo());
        assert_eq!(*blocks(&map), new);
    }
}
