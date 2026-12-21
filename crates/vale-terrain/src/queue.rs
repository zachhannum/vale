//! The queue of a flood.

/// The number of bits of a key.
const BITS: usize = 64;

/// The cells of a flood by their level. The queue gives the lowest level
/// first, and of two cells at one level, the cell that went in first. No
/// cell goes in below the level that the queue gave last.
///
/// This is a radix heap (Ahuja et al. 1990). A cell is in the bucket of the
/// highest bit in which its key differs from the last key. Each bucket keeps
/// its cells in the order in which they went in.
pub(crate) struct FloodQueue {
    buckets: Vec<Vec<(u64, u32)>>,
    /// The buckets with cells, one bit for each bucket after the first.
    filled: u64,
    /// The next cell of the first bucket, which holds the cells at `last`.
    next: usize,
    last: u64,
}

/// A number with the order of `f64::total_cmp`.
fn key(level: f64) -> u64 {
    let bits = level.to_bits();
    bits ^ ((((bits as i64) >> 63) as u64) | 1 << 63)
}

fn level(key: u64) -> f64 {
    let sign = if key >> 63 == 1 { 1 << 63 } else { u64::MAX };
    f64::from_bits(key ^ sign)
}

impl FloodQueue {
    pub(crate) fn new() -> FloodQueue {
        FloodQueue {
            buckets: vec![Vec::new(); BITS + 1],
            filled: 0,
            next: 0,
            last: 0,
        }
    }

    /// Takes out all the cells, so a new flood can start at each level.
    pub(crate) fn clear(&mut self) {
        self.buckets.iter_mut().for_each(Vec::clear);
        (self.filled, self.next, self.last) = (0, 0, 0);
    }

    pub(crate) fn push(&mut self, at: f64, cell: u32) {
        let key = key(at);
        debug_assert!(key >= self.last, "a cell below the flood");
        self.put(key, cell);
    }

    fn put(&mut self, key: u64, cell: u32) {
        let bucket = BITS - (key ^ self.last).leading_zeros() as usize;
        if bucket > 0 {
            self.filled |= 1 << (bucket - 1);
        }
        self.buckets[bucket].push((key, cell));
    }

    pub(crate) fn pop(&mut self) -> Option<(f64, u32)> {
        if self.next == self.buckets[0].len() {
            self.buckets[0].clear();
            self.next = 0;
            if self.filled == 0 {
                return None;
            }
            // The lowest bucket holds the lowest key. Its cells go to the
            // buckets below it, which are empty.
            let bucket = self.filled.trailing_zeros() as usize + 1;
            self.filled &= self.filled - 1;
            let mut cells = std::mem::take(&mut self.buckets[bucket]);
            self.last = cells.iter().map(|c| c.0).min().unwrap_or(self.last);
            for &(key, cell) in &cells {
                self.put(key, cell);
            }
            cells.clear();
            self.buckets[bucket] = cells;
        }
        let (key, cell) = self.buckets[0][self.next];
        self.next += 1;
        Some((level(key), cell))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::Low;
    use std::collections::BinaryHeap;

    #[test]
    fn the_queue_gives_the_cells_in_the_order_of_a_heap() {
        let mut queue = FloodQueue::new();
        for round in 0..3u32 {
            let mut heap = BinaryHeap::new();
            let mut random = 7 + round;
            let mut draw = || {
                random = crate::flow::mix(random);
                random
            };
            let mut pushes = 0;
            queue.clear();
            for _ in 0..200 {
                let at = f64::from(draw() % 50) * 0.5 - 9.0;
                queue.push(at, pushes);
                heap.push(Low(at, pushes, pushes as usize));
                pushes += 1;
            }
            while let Some(Low(at, _, cell)) = heap.pop() {
                assert_eq!(queue.pop(), Some((at, cell as u32)));
                for _ in 0..draw() % 3 {
                    if pushes > 3000 {
                        break;
                    }
                    let up = match draw() % 3 {
                        0 => at.next_up(),
                        1 => at + f64::from(draw() % 40),
                        _ => at,
                    };
                    queue.push(up, pushes);
                    heap.push(Low(up, pushes, pushes as usize));
                    pushes += 1;
                }
            }
            assert_eq!(queue.pop(), None);
        }
    }
}
