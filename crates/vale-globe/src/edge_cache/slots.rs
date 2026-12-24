//! The slots of the cache and the tiles in them.

use std::collections::HashMap;

use super::Tile;

/// A tile of a layer. The number is that of the layer.
pub(super) type Key = (u32, Tile);

#[derive(Clone, Copy)]
struct Held {
    key: Key,
    /// The last frame that read the tile.
    seen: u64,
}

/// The tile of each slot. A new tile takes an empty slot, or the slot of the
/// tile that no frame read for the longest time.
pub(super) struct Slots {
    by_key: HashMap<Key, u32>,
    held: Vec<Option<Held>>,
    empty: Vec<u32>,
    /// The slots to take next, the oldest one last, for the frame.
    victims: (u64, Vec<u32>),
}

impl Slots {
    pub fn new(count: u32) -> Slots {
        Slots {
            by_key: HashMap::new(),
            held: vec![None; count as usize],
            empty: (0..count).rev().collect(),
            victims: (0, Vec::new()),
        }
    }

    pub fn count(&self) -> usize {
        self.held.len()
    }

    pub fn used(&self) -> usize {
        self.by_key.len()
    }

    pub fn get(&self, key: Key) -> Option<u32> {
        self.by_key.get(&key).copied()
    }

    /// The tiles in the slots.
    pub fn keys(&self) -> impl Iterator<Item = Key> {
        self.by_key.keys().copied()
    }

    /// Keeps a tile for the frame. `None`: the tile has no slot.
    pub fn see(&mut self, key: Key, frame: u64) -> Option<u32> {
        let slot = self.get(key)?;
        if let Some(held) = &mut self.held[slot as usize] {
            held.seen = frame;
        }
        Some(slot)
    }

    /// Puts a new tile in a slot, and gives the slot and the tile that was in
    /// it. `None`: the frame reads the tile of each slot.
    pub fn put(&mut self, key: Key, frame: u64) -> Option<(u32, Option<Key>)> {
        debug_assert!(self.get(key).is_none(), "the tile has a slot");
        let (slot, old) = match self.empty.pop() {
            Some(slot) => (slot, None),
            None => {
                let slot = self.victim(frame)?;
                let old = self.held[slot as usize].map(|held| held.key);
                if let Some(old) = old {
                    self.by_key.remove(&old);
                }
                (slot, old)
            }
        };
        self.held[slot as usize] = Some(Held { key, seen: frame });
        self.by_key.insert(key, slot);
        Some((slot, old))
    }

    /// Takes a tile out of its slot.
    pub fn remove(&mut self, key: Key) -> Option<u32> {
        let slot = self.by_key.remove(&key)?;
        self.held[slot as usize] = None;
        self.empty.push(slot);
        Some(slot)
    }

    /// At most `count` tiles that the frame did not read, the oldest first.
    pub fn oldest(&self, count: usize, frame: u64) -> Vec<Key> {
        let mut out: Vec<Held> = (self.held.iter().flatten())
            .filter(|held| held.seen < frame)
            .copied()
            .collect();
        out.sort_unstable_by_key(|held| (held.seen, held.key));
        out.truncate(count);
        out.into_iter().map(|held| held.key).collect()
    }

    fn victim(&mut self, frame: u64) -> Option<u32> {
        if self.victims.0 != frame {
            let seen = |slot: &u32| self.held[*slot as usize].map(|held| (held.seen, held.key));
            let mut slots: Vec<u32> = (0..self.held.len() as u32)
                .filter(|slot| seen(slot).is_some_and(|(at, _)| at < frame))
                .collect();
            slots.sort_unstable_by_key(|slot| std::cmp::Reverse(seen(slot)));
            self.victims = (frame, slots);
        }
        while let Some(slot) = self.victims.1.pop() {
            // A layer after the first one can read the tile in this frame.
            if self.held[slot as usize].is_some_and(|held| held.seen < frame) {
                return Some(slot);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(x: u32) -> Key {
        (0, Tile::new(0, 0, x, 0))
    }

    #[test]
    fn a_new_tile_takes_the_slot_of_the_oldest_tile() {
        let mut slots = Slots::new(3);
        for x in 0..3 {
            assert!(slots.put(key(x), 1).is_some_and(|(_, old)| old.is_none()));
        }
        slots.see(key(0), 2);
        slots.see(key(2), 3);
        let place = slots.get(key(1));
        let (slot, old) = slots.put(key(7), 4).unwrap();
        assert_eq!((Some(slot), old), (place, Some(key(1))));
        assert_eq!(slots.put(key(8), 4).unwrap().1, Some(key(0)));
        assert_eq!(slots.get(key(0)), None);
        assert_eq!(slots.used(), 3);
    }

    #[test]
    fn a_tile_of_the_frame_keeps_its_slot() {
        let mut slots = Slots::new(2);
        slots.put(key(0), 1);
        slots.put(key(1), 1);
        slots.see(key(0), 2);
        assert_eq!(slots.put(key(2), 2).unwrap().1, Some(key(1)));
        assert_eq!(slots.put(key(3), 2), None);
        // A second layer reads a tile after the first layer took a slot.
        let mut slots = Slots::new(3);
        for x in 0..3 {
            slots.put(key(x), 1);
        }
        assert_eq!(slots.put(key(3), 2).unwrap().1, Some(key(0)));
        slots.see(key(1), 2);
        assert_eq!(slots.put(key(4), 2).unwrap().1, Some(key(2)));
        assert_eq!(slots.put(key(5), 2), None);
    }

    #[test]
    fn a_removed_tile_leaves_an_empty_slot() {
        let mut slots = Slots::new(1);
        let (slot, _) = slots.put(key(0), 1).unwrap();
        assert_eq!(slots.remove(key(0)), Some(slot));
        assert_eq!(slots.remove(key(0)), None);
        assert_eq!(slots.put(key(1), 1), Some((slot, None)));
    }
}
