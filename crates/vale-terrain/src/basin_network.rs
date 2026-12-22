//! The network of streams at the start of a basin.
//!
//! The network is a tree of streams, as the network of the Mountains mode
//! (Génevaux et al. 2013). A random flood from the seeds, which are the
//! drawn rivers and the outlets, gives the tree, and the divides form where
//! two floods meet. The bed of each stream rises upstream with the slope of
//! the stream-power law (Whipple and Tucker 1999).

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::f64::consts::SQRT_2;

use crate::basin::{AREA_EXPONENT, fractal};
use crate::flow::{Grid, NONE, Window};
use crate::heightmap::hash;
use crate::math::angle;
use crate::par;

/// The weights of the flood: the distance from the seeds, the old ground
/// for a height of the Height setting, the smooth noise, and the noise of
/// each cell.
const PULL: f64 = 0.4;
const DOWNHILL: f64 = 3.0;
const SMOOTH: f64 = 0.45;
const WHITE: f64 = 0.12;

/// The water of the smallest stream, in cells. The slope of a bed falls for
/// more water.
const CHANNEL: f64 = 2.0;

/// The part of the cells below the full height of the network.
const FULL: f64 = 0.8;

/// A stream is a main stream if it has this part of the water at its
/// outlet.
const MAIN: f64 = 0.1;

/// An exit is an outlet if it has this part of the water of its part of the
/// area, and if it is this part of the half-width away from the larger
/// outlets.
const EXIT_SHARE: f64 = 0.04;
const EXIT_GAP: f64 = 0.7;

/// The cells that the network grows on.
pub(crate) struct Ground<'a> {
    pub(crate) window: &'a Window,
    pub(crate) inside: &'a [bool],
    /// The old ground, in 16-bit steps.
    pub(crate) old: &'a [f64],
    /// The water of each cell, in cells of even rain.
    pub(crate) water: &'a [f64],
    /// The Height setting, in 16-bit steps.
    pub(crate) height: f64,
    /// The size of the bends of the network, in radians.
    pub(crate) size: f64,
    pub(crate) seed: u32,
}

/// A tree of streams.
pub(crate) struct Network {
    /// The number of cells in a row of the window.
    side: usize,
    /// The cell that each cell drains to, or `NONE` for a seed and for a
    /// cell that the flood does not reach.
    down: Vec<u32>,
    /// The cells of the tree. Each cell is after the cell that it drains to.
    order: Vec<u32>,
    /// The water of each cell with the water from upstream.
    water: Vec<f64>,
}

impl Ground<'_> {
    /// Grows the tree from `seeds`. `distance` gives the distance of each
    /// cell from the seeds, in radians.
    pub(crate) fn grow(&self, seeds: &[usize], distance: &[f64]) -> Network {
        let (window, side) = (self.window, self.window.cells);
        let count = self.inside.len();
        let weight = par::cells(count, |i| {
            if !self.inside[i] {
                return 0.0;
            }
            let p = window.cell_dir(i % side, i / side);
            let white = hash(i as u32, 0, self.seed, 7);
            PULL * distance[i] / self.size
                + DOWNHILL * self.old[i] / self.height
                + SMOOTH * fractal(p, self.size, self.seed)
                + WHITE * f64::from(white) / f64::from(u32::MAX)
        });
        let key = |i: usize| Reverse(((weight[i] * 1e9) as i64, i));
        let mut done = vec![false; count];
        let mut down = vec![NONE; count];
        let mut order = Vec::new();
        let mut heap = BinaryHeap::new();
        for &i in seeds {
            if !std::mem::replace(&mut done[i], true) {
                heap.push(key(i));
            }
        }
        while let Some(Reverse((_, i))) = heap.pop() {
            order.push(i as u32);
            for j in window.neighbors(i) {
                if j != NONE && self.inside[j as usize] && !done[j as usize] {
                    done[j as usize] = true;
                    down[j as usize] = i as u32;
                    heap.push(key(j as usize));
                }
            }
        }
        let mut water = self.water.to_vec();
        for &i in order.iter().rev() {
            let to = down[i as usize];
            if to != NONE {
                water[to as usize] += water[i as usize];
            }
        }
        Network {
            side,
            down,
            order,
            water,
        }
    }

    /// The cells of `rim` where the streams of a part of the area leave it.
    /// The streams also drain to `coast`. `rim` holds the cells of the side
    /// where the old ground does not rise out of the area, `edge` is the
    /// distance of each cell to the side, and `radius` is the half-width of
    /// the area, in radians.
    pub(crate) fn exits(
        &self,
        rim: &[usize],
        coast: &[usize],
        edge: &[f64],
        radius: f64,
    ) -> Vec<usize> {
        let side = self.window.cells;
        let net = self.grow(&[coast, rim].concat(), edge);
        let all: f64 = (rim.iter().chain(coast)).map(|&i| net.water[i]).sum();
        let mut largest = rim.to_vec();
        largest.sort_by(|&a, &b| net.water[b].total_cmp(&net.water[a]).then(a.cmp(&b)));
        let dir = |i: usize| self.window.cell_dir(i % side, i / side);
        let mut exits: Vec<usize> = Vec::new();
        for i in largest {
            let first = exits.is_empty() && coast.is_empty();
            if !first && net.water[i] < EXIT_SHARE * all {
                break;
            }
            let far = |&j: &usize| angle(dir(i), dir(j)) >= EXIT_GAP * radius;
            if exits.iter().all(far) {
                exits.push(i);
            }
        }
        exits
    }
}

impl Network {
    /// The height of each cell of the tree over its seed, from 0 to 1.
    pub(crate) fn heights(&self) -> Vec<f64> {
        let mut heights = vec![0.0; self.down.len()];
        let mut all = Vec::new();
        for (i, run) in self.links() {
            let below = heights[self.down[i] as usize];
            heights[i] = below + run / self.water[i].max(CHANNEL).powf(AREA_EXPONENT);
            all.push(heights[i]);
        }
        if all.is_empty() {
            return heights;
        }
        let place = ((all.len() as f64 * FULL) as usize).min(all.len() - 1);
        let full = (*all.select_nth_unstable_by(place, f64::total_cmp).1).max(f64::MIN_POSITIVE);
        for h in &mut heights {
            // A soft cap at the full height.
            let t = *h / full;
            *h = t / (1.0 + t.powi(4)).powf(0.25);
        }
        heights
    }

    /// The level of the main stream below each cell: the lowest old ground
    /// at the stream and upstream of it. `seeds` gives the level of each
    /// seed. The second value is the length of the main streams of the seeds
    /// of `outlets`, in cells.
    pub(crate) fn floors(
        &self,
        lowest: impl Fn(usize) -> f64,
        seeds: &[(usize, f64)],
        outlets: &[usize],
    ) -> (Vec<f64>, f64) {
        let count = self.down.len();
        let mut at_outlet = vec![f64::INFINITY; count];
        for &o in outlets {
            at_outlet[o] = self.water[o];
        }
        let mut main = vec![false; count];
        let mut length = 0.0;
        for (i, run) in self.links() {
            at_outlet[i] = at_outlet[self.down[i] as usize];
            // The water of a small outlet makes no main stream.
            main[i] = self.water[i] >= (MAIN * at_outlet[i]).max(4.0 * CHANNEL);
            if main[i] {
                length += run;
            }
        }
        let mut floor = vec![f64::MAX; count];
        for &i in self.order.iter().rev() {
            let i = i as usize;
            if main[i] {
                floor[i] = floor[i].min(lowest(i));
                let to = self.down[i] as usize;
                floor[to] = floor[to].min(floor[i]);
            }
        }
        for &(c, level) in seeds {
            floor[c] = level;
        }
        for (i, _) in self.links() {
            if !main[i] {
                floor[i] = floor[self.down[i] as usize];
            }
        }
        (floor, length)
    }

    /// The cells of the tree that drain to another cell, from the seeds up,
    /// each with the length of its link, in cells.
    fn links(&self) -> impl Iterator<Item = (usize, f64)> + '_ {
        (self.order.iter())
            .map(|&i| i as usize)
            .filter(|&i| self.down[i] != NONE)
            .map(|i| {
                let to = self.down[i] as usize;
                let across = i % self.side != to % self.side && i / self.side != to / self.side;
                (i, if across { SQRT_2 } else { 1.0 })
            })
    }
}
