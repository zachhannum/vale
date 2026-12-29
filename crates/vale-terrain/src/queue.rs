//! The queues of a flood.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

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

/// The end of the list of a band.
const NONE: u32 = u32::MAX;

/// A `FloodQueue` for a flood that puts each cell in one time, from level 0
/// up. It gives the cells in the same order in less time.
///
/// Each band of levels keeps a list of its cells. Only the lowest band with
/// cells has them in order.
pub(crate) struct BandQueue {
    /// The number of bands for one meter.
    scale: f64,
    /// The last cell that went into each band.
    bands: Vec<u32>,
    /// The key of each cell, and the cell that went into its band before it.
    cells: Vec<(u64, u32)>,
    /// The open band.
    band: usize,
    /// The cells that the open band had at its start, from the highest one.
    sorted: Vec<(u64, u32)>,
    /// The cells that went into the open band later: the key, the number of
    /// the push, and the cell.
    late: BinaryHeap<Reverse<(u64, u32, u32)>>,
    pushes: u32,
}

impl BandQueue {
    /// A queue for the cells from 0 to `count`. `top` is about the highest
    /// level. A cell can be higher.
    pub(crate) fn new(count: usize, top: f64) -> BandQueue {
        let bands = (count / 2).max(1);
        let mut queue = BandQueue {
            scale: bands as f64 / top.max(1.0),
            bands: vec![NONE; bands],
            cells: vec![(0, NONE); count],
            band: 0,
            sorted: Vec::new(),
            late: BinaryHeap::new(),
            pushes: 0,
        };
        queue.open(0);
        queue
    }

    pub(crate) fn push(&mut self, at: f64, cell: u32) {
        let band = ((at * self.scale) as usize).min(self.bands.len() - 1);
        debug_assert!(band >= self.band, "a cell below the flood");
        if band == self.band {
            self.late.push(Reverse((key(at), self.pushes, cell)));
            self.pushes += 1;
        } else {
            self.cells[cell as usize] = (key(at), self.bands[band]);
            self.bands[band] = cell;
        }
    }

    fn open(&mut self, band: usize) {
        self.band = band;
        let mut cell = self.bands[band];
        while cell != NONE {
            let (key, before) = self.cells[cell as usize];
            self.sorted.push((key, cell));
            cell = before;
        }
        // The list starts with the last cell, and the sort keeps the order of
        // the cells at one level.
        self.sorted.sort_by_key(|&(key, _)| Reverse(key));
    }

    pub(crate) fn pop(&mut self) -> Option<(f64, u32)> {
        loop {
            // A late cell went in after each sorted cell of its level.
            let late = self.late.peek().map(|&Reverse((key, ..))| key);
            if let Some(&(key, cell)) = self.sorted.last()
                && late.is_none_or(|late| key <= late)
            {
                self.sorted.pop();
                return Some((level(key), cell));
            }
            if let Some(Reverse((key, _, cell))) = self.late.pop() {
                return Some((level(key), cell));
            }
            let next = self.bands[self.band + 1..]
                .iter()
                .position(|&c| c != NONE)?;
            self.open(self.band + 1 + next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::Low;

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

    #[test]
    fn the_bands_give_the_cells_in_the_order_of_the_flood_queue() {
        for (seed, step) in [(1u32, 0.0), (2, 1e-4), (3, 0.5), (4, 40.0)] {
            let count = 3000;
            let mut random = seed;
            let mut draw = || {
                random = crate::flow::mix(random.wrapping_add(seed));
                f64::from(random % 1000)
            };
            let mut flood = FloodQueue::new();
            // Some cells are above the top.
            let mut bands = BandQueue::new(count, 200.0);
            let mut pushes = 0;
            for _ in 0..500 {
                let at = (draw() - 400.0).max(0.0) * 0.5;
                flood.push(at, pushes);
                bands.push(at, pushes);
                pushes += 1;
            }
            while let Some((at, cell)) = flood.pop() {
                assert_eq!(bands.pop(), Some((at, cell)));
                for _ in 0..2 {
                    if (pushes as usize) < count {
                        let up = at + (draw() % 8.0) * step;
                        flood.push(up, pushes);
                        bands.push(up, pushes);
                        pushes += 1;
                    }
                }
            }
            assert_eq!(bands.pop(), None);
        }
    }
}
