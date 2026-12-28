//! Turns the rock layers on and off, and changes the size of the rock cells.

use super::*;

impl Heightmap {
    /// Turns the rock layers off with `None`, or on with cells of a size in
    /// `ROCK_CELLS`. A new size keeps the layers. Layers that were off start
    /// as plain rock. Outside a stroke, the change is one undo step. Returns
    /// whether the setting changed.
    pub fn set_rock_detail(&mut self, cell: Option<usize>) -> bool {
        if cell == self.rock().map(RockMap::cell_size) {
            return false;
        }
        let new = cell.map(|cell| match self.rock() {
            Some(rock) => rock.resampled(self, cell),
            None => RockMap::new(self.face_size(), cell),
        });
        let alone = !self.in_stroke();
        if alone {
            self.begin_stroke();
        }
        self.set_rock(new);
        if alone {
            self.end_stroke();
        }
        true
    }

    /// Makes all the rock plain. In a stroke, the undo step of the stroke
    /// holds the change.
    pub fn clear_rock(&mut self) {
        let plain = self.rock().map(RockMap::untouched);
        self.set_rock(plain);
    }
}

impl RockMap {
    /// The rock in cells of another size. Each new cell takes the layers of
    /// one old cell, at their elevations.
    fn resampled(&self, ground: &Heightmap, cell: usize) -> RockMap {
        let mut new = RockMap {
            cell,
            ..self.untouched()
        };
        let side = TILE_SIZE / self.cell;
        new.edit(&self.tiles(), |new, key| {
            let old = self.read(key)?;
            let ground = ground.rock_ground(new, key);
            Some(new.rewritten(key, |at, column| {
                let first = [at % (TILE_SIZE / cell), at / (TILE_SIZE / cell)].map(|k| k * cell);
                let old_at = |dx: usize, dy: usize| {
                    (first[1] + dy) / self.cell * side + (first[0] + dx) / self.cell
                };
                let parts = cell.div_ceil(self.cell);
                let all = (0..parts * parts)
                    .map(|k| old_at(k % parts * self.cell, k / parts * self.cell));
                let from = std::iter::once(old_at(cell / 2, cell / 2))
                    .chain(all)
                    .find(|&at| old.pieces(at).len() > 0);
                if let Some(from) = from {
                    column.pieces.extend(old.pieces(from));
                    column.fit(ground[at]);
                    column.settle(0);
                }
            }))
        });
        new
    }
}
