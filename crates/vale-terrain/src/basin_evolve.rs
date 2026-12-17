//! The landscape evolution of the basin brush.
//!
//! `route` sends the water of each cell of an area to the rivers of the
//! area, and `evolve` changes the cells with uplift, stream-power erosion,
//! deposition, and hillslope diffusion: dh/dt = U − K·A^m·S + D∇²h, with
//! n = 1.
//!
//! The route fills the pits with a Priority-Flood from the rivers, with a
//! small step up in each pit (Barnes, Lehman, and Mulla 2014). Water on a
//! hillslope spreads to all lower neighbors (Freeman 1991), with the
//! contour lengths of Quinn et al. (1991). Water in a channel goes to one
//! neighbor, in the D-infinity direction of Tarboton (1997). The erosion is
//! the implicit step of Braun and Willett (2013), with the weights of the
//! receivers. The sediment of each step goes down the receivers, and a
//! cell with more sediment than its transport capacity keeps a small part
//! of the excess (Musgrave, Kolb, and Mace 1989; Mei, Decaudin, and Hu
//! 2007).

use std::collections::BinaryHeap;
use std::f64::consts::{FRAC_PI_4, SQRT_2};

use crate::basin::{AREA_EXPONENT, Low};
use crate::flow::{Grid, NONE, OUT, SIDES, Window, mix, valley_reach};

/// The exponent of the slope in the spread of hillslope water (Freeman
/// 1991).
const SPREAD: f64 = 1.1;

/// The contour length to a side neighbor and to a diagonal neighbor, in
/// cells (Quinn et al. 1991).
const CONTOUR: [f64; 2] = [0.5, 0.354];

/// The 8 facets of D-infinity: a side neighbor and a diagonal neighbor next
/// to it, as places in `STEPS`.
const FACETS: [(usize, usize); 8] = [
    (0, 4),
    (0, 6),
    (1, 5),
    (1, 7),
    (2, 4),
    (2, 5),
    (3, 6),
    (3, 7),
];

/// A cell is in a lake if the filled level is above its level by more than
/// this part of the relief.
const LAKE_DEPTH: f64 = 1e-9;

/// The cells of a basin and its rivers. Each chain is the cells of one
/// river from its source to its end. The receiver of a chain cell is the
/// next cell, and the receiver of the last cell is its end: `OUT` or a cell
/// of the river that it joins.
pub(crate) struct Area<'a> {
    pub(crate) window: &'a Window,
    pub(crate) inside: &'a [bool],
    pub(crate) chains: &'a [Vec<usize>],
    pub(crate) ends: &'a [u32],
    /// More cells that drain out of the area at fixed levels, as the river
    /// ends with `OUT` do.
    pub(crate) outlets: &'a [usize],
}

/// A part of the water of a cell that goes to one receiver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Link {
    /// The receiver, or `OUT`.
    pub(crate) to: u32,
    /// The part of the water. The parts of a cell sum to 1.
    pub(crate) weight: f64,
    /// The distance to the receiver, in cells.
    pub(crate) run: f64,
}

/// The flow of the water over an area.
pub(crate) struct Routing {
    /// The routed cells, each after its receivers: the river cells from the
    /// ends up, then the other cells from the lowest filled level up.
    pub(crate) order: Vec<u32>,
    /// The level of each cell with its pits filled. It goes up strictly
    /// from the rivers along the flood.
    pub(crate) filled: Vec<f64>,
    /// The water that each cell drains, its own water included.
    pub(crate) water: Vec<f64>,
    /// The cells with one receiver: the river cells and the cells with
    /// channel water or more.
    pub(crate) channel: Vec<bool>,
    /// The place of each cell in `order`, or `NONE` for a cell that the
    /// flood does not reach.
    rank: Vec<u32>,
    /// The cell from which the flood reached each cell. For a river cell, its
    /// fixed receiver.
    parent: Vec<u32>,
    /// The number of river and outlet cells. They are first in `order`.
    rivers: usize,
    /// The first link of each cell and the number of its links.
    span: Vec<(u32, u8)>,
    links: Vec<Link>,
    heap: BinaryHeap<Low>,
    /// A factor of the channel water of each cell, or empty for 1.
    pub(crate) channel_scale: Vec<f64>,
}

impl Routing {
    pub(crate) fn new(count: usize) -> Routing {
        Routing {
            order: Vec::with_capacity(count),
            filled: vec![0.0; count],
            water: vec![0.0; count],
            channel: vec![false; count],
            rank: vec![NONE; count],
            parent: vec![NONE; count],
            rivers: 0,
            span: vec![(0, 0); count],
            links: Vec::with_capacity(count * 2),
            heap: BinaryHeap::with_capacity(count),
            channel_scale: Vec::new(),
        }
    }

    /// The receivers of a cell. A cell that the flood does not reach has
    /// none.
    pub(crate) fn links(&self, i: usize) -> &[Link] {
        let (first, count) = self.span[i];
        &self.links[first as usize..first as usize + count as usize]
    }

    /// The receiver with the largest part of the water of a cell.
    pub(crate) fn primary(&self, i: usize) -> Option<u32> {
        let links = self.links(i);
        let best = links.iter().max_by(|a, b| a.weight.total_cmp(&b.weight));
        best.map(|link| link.to)
    }

    pub(crate) fn is_routed(&self, i: usize) -> bool {
        self.rank[i] != NONE
    }

    /// A river or outlet cell: a cell with a fixed level.
    pub(crate) fn is_river(&self, i: usize) -> bool {
        (self.rank[i] as usize) < self.rivers
    }

    /// Routes the water of the area over `levels`. `water` is the water of
    /// each cell, and a cell with `channel_water` or more drained water is a
    /// channel. `seed` turns the channels to one side or the other.
    pub(crate) fn route(
        &mut self,
        area: &Area,
        levels: &[f64],
        water: &[f64],
        channel_water: f64,
        seed: u32,
    ) {
        self.flood(area, levels);
        self.accumulate(area, water, channel_water, seed);
    }

    fn flood(&mut self, area: &Area, levels: &[f64]) {
        self.order.clear();
        self.rank.fill(NONE);
        self.parent.fill(NONE);
        self.filled.copy_from_slice(levels);
        for (chain, &end) in area.chains.iter().zip(area.ends) {
            for (k, &c) in chain.iter().enumerate() {
                if self.parent[c] == NONE {
                    self.parent[c] = chain.get(k + 1).map_or(end, |&next| next as u32);
                    self.order.push(c as u32);
                }
            }
        }
        for &c in area.outlets {
            if self.parent[c] == NONE {
                self.parent[c] = OUT;
                self.order.push(c as u32);
            }
        }
        self.rivers = self.order.len();
        // The river cells go in order of their count of steps to `OUT`, so
        // each one is after its receiver. `rank` holds the counts for now.
        let mut path = Vec::new();
        for k in 0..self.rivers {
            let mut c = self.order[k] as usize;
            let mut steps = loop {
                if self.rank[c] != NONE {
                    break self.rank[c] + 1;
                }
                path.push(c);
                match self.parent[c] {
                    OUT | NONE => break 0,
                    _ if path.len() > self.rivers => break 0,
                    next if self.parent[next as usize] == NONE => break 0,
                    next => c = next as usize,
                }
            };
            for &c in path.iter().rev() {
                if self.rank[c] == NONE {
                    self.rank[c] = steps;
                    steps += 1;
                }
            }
            path.clear();
        }
        let rank = &self.rank;
        self.order.sort_by_key(|&c| rank[c as usize]);
        self.rank.fill(NONE);
        let mut pushes = 0;
        for (k, &c) in self.order.iter().enumerate() {
            self.rank[c as usize] = k as u32;
            self.heap.push(Low(levels[c as usize], pushes, c as usize));
            pushes += 1;
        }
        while let Some(Low(level, _, i)) = self.heap.pop() {
            if self.rank[i] == NONE {
                self.rank[i] = self.order.len() as u32;
                self.order.push(i as u32);
            }
            for j in area.window.neighbors(i) {
                let j = j as usize;
                if j == NONE as usize || !area.inside[j] || self.parent[j] != NONE {
                    continue;
                }
                self.parent[j] = i as u32;
                self.filled[j] = if levels[j] > level {
                    levels[j]
                } else {
                    level.next_up()
                };
                self.heap.push(Low(self.filled[j], pushes, j));
                pushes += 1;
            }
        }
    }

    fn accumulate(&mut self, area: &Area, water: &[f64], channel_water: f64, seed: u32) {
        self.links.clear();
        self.water.fill(0.0);
        self.channel.fill(false);
        self.span.fill((0, 0));
        for &i in &self.order {
            self.water[i as usize] = water[i as usize];
        }
        let side = area.window.cells;
        for k in (0..self.order.len()).rev() {
            let i = self.order[k] as usize;
            let first = self.links.len();
            let a = self.water[i];
            if k < self.rivers {
                let to = self.parent[i];
                let run = if to == OUT {
                    1.0
                } else {
                    run(side, i, to as usize)
                };
                self.links.push(Link {
                    to,
                    weight: 1.0,
                    run,
                });
                self.channel[i] = true;
            } else if a
                >= self
                    .channel_scale
                    .get(i)
                    .map_or(channel_water, |s| channel_water * s)
            {
                let to = self.channel_receiver(area.window, i, seed);
                let run = run(side, i, to);
                self.links.push(Link {
                    to: to as u32,
                    weight: 1.0,
                    run,
                });
                self.channel[i] = true;
            } else {
                self.spread(area.window, i);
            }
            let count = self.links.len() - first;
            self.span[i] = (first as u32, count as u8);
            for link in &self.links[first..] {
                if link.to != OUT {
                    self.water[link.to as usize] += a * link.weight;
                }
            }
        }
    }

    /// A neighbor that the flood took before cell `i` and that is lower on
    /// the filled levels.
    fn is_below(&self, i: usize, j: u32) -> bool {
        j != NONE
            && self.rank[j as usize] < self.rank[i]
            && self.filled[j as usize] < self.filled[i]
    }

    /// The one receiver of a channel cell: the side or the diagonal
    /// neighbor of the steepest D-infinity facet, by the angle of the flow
    /// in the facet and a fixed number of the cell.
    fn channel_receiver(&self, window: &Window, i: usize, seed: u32) -> usize {
        let near = window.neighbors(i);
        let e0 = self.filled[i];
        let mut best: Option<(f64, u32)> = None;
        for (s, d) in FACETS {
            let (js, jd) = (near[s], near[d]);
            if js == NONE || jd == NONE || !self.is_routed(js as usize) {
                continue;
            }
            if !self.is_routed(jd as usize) {
                continue;
            }
            let (e1, e2) = (self.filled[js as usize], self.filled[jd as usize]);
            let (s1, s2) = (e0 - e1, e1 - e2);
            let angle = s2.atan2(s1);
            let (angle, slope) = if angle < 0.0 {
                (0.0, s1)
            } else if angle > FRAC_PI_4 {
                (FRAC_PI_4, (e0 - e2) / SQRT_2)
            } else {
                (angle, s1.hypot(s2))
            };
            if slope > 0.0 && best.is_none_or(|(b, _)| slope > b) {
                let pick = if angle / FRAC_PI_4 > unit(i, seed) {
                    jd
                } else {
                    js
                };
                best = Some((slope, pick));
            }
        }
        if let Some((_, pick)) = best
            && self.is_below(i, pick)
        {
            return pick as usize;
        }
        let mut steepest: Option<(f64, u32)> = None;
        for (k, &j) in near.iter().enumerate() {
            if !self.is_below(i, j) {
                continue;
            }
            let slope = (e0 - self.filled[j as usize]) / if k < 4 { 1.0 } else { SQRT_2 };
            if steepest.is_none_or(|(b, _)| slope > b) {
                steepest = Some((slope, j));
            }
        }
        steepest.map_or(self.parent[i], |(_, j)| j) as usize
    }

    /// Spreads the water of a hillslope cell over its lower neighbors, by
    /// the slope to the power `SPREAD` times the contour length.
    fn spread(&mut self, window: &Window, i: usize) {
        let first = self.links.len();
        let mut total = 0.0;
        for (k, &j) in window.neighbors(i).iter().enumerate() {
            if !self.is_below(i, j) {
                continue;
            }
            let (run, contour) = if k < 4 {
                (1.0, CONTOUR[0])
            } else {
                (SQRT_2, CONTOUR[1])
            };
            let weight = ((self.filled[i] - self.filled[j as usize]) / run).powf(SPREAD) * contour;
            total += weight;
            self.links.push(Link { to: j, weight, run });
        }
        if total > 0.0 {
            self.links[first..]
                .iter_mut()
                .for_each(|l| l.weight /= total);
        } else {
            self.links.truncate(first);
            let to = self.parent[i];
            let run = run(window.cells, i, to as usize);
            self.links.push(Link {
                to,
                weight: 1.0,
                run,
            });
        }
    }
}

/// The distance from cell `i` to its neighbor `j`, in cells.
fn run(side: usize, i: usize, j: usize) -> f64 {
    if i % side == j % side || i / side == j / side {
        1.0
    } else {
        SQRT_2
    }
}

/// A fixed number from 0 to less than 1 for a cell and a seed.
fn unit(i: usize, seed: u32) -> f64 {
    f64::from(mix(mix(seed) ^ i as u32)) / 4_294_967_296.0
}

/// The settings of a run of `evolve`. Each slice has one value for each
/// cell of the window.
pub(crate) struct Evolution<'a> {
    /// The fixed levels of the river cells.
    pub(crate) rivers: &'a [f64],
    /// The uplift rate U.
    pub(crate) uplift: &'a [f64],
    /// The water of each cell, as for `Routing::route`.
    pub(crate) water: &'a [f64],
    /// The area of each cell, in the units of `water`.
    pub(crate) cell_area: &'a [f64],
    pub(crate) channel_water: f64,
    /// The erodibility K of a channel cell and of a hillslope cell.
    pub(crate) erodibility: f64,
    pub(crate) hill_erodibility: f64,
    /// The deposition g, from 0 for none to 1: the part of the excess
    /// sediment of a cell that the cell keeps over the whole run.
    pub(crate) deposition: f64,
    /// The diffusivity D, in cells squared per unit of time.
    pub(crate) diffusion: f64,
    pub(crate) dt: f64,
    pub(crate) steps: usize,
    pub(crate) seed: u32,
    /// The highest level of each cell, or none. A deposit can rise above
    /// it.
    pub(crate) ceiling: Option<&'a [f64]>,
    /// The highest level of each cell with its deposits, or none.
    pub(crate) top: Option<&'a [f64]>,
    /// The fixed levels of the cells outside the area for the diffusion, or
    /// none for no flux across the side.
    pub(crate) side: Option<&'a [f64]>,
    /// More cells that keep their levels in `rivers`. Their water flows on
    /// as on the other cells.
    pub(crate) pinned: &'a [usize],
    /// A factor of the erodibility of each cell, or none.
    pub(crate) rock: Option<&'a [f64]>,
    /// A factor of the channel water of each cell, or none.
    pub(crate) channel_scale: Option<&'a [f64]>,
}

/// Runs the steps of the evolution on the inside cells of `levels`. The
/// river cells take their fixed levels. Gives the volume of the sediment
/// that leaves the area, in cell areas times levels, or `None` if `stop`
/// is true before a step.
pub(crate) fn evolve(
    area: &Area,
    run: &Evolution,
    levels: &mut [f64],
    stop: &dyn Fn() -> bool,
) -> Option<f64> {
    let count = levels.len();
    let dt = run.dt;
    let mut routing = Routing::new(count);
    if let Some(scale) = run.channel_scale {
        routing.channel_scale = scale.to_vec();
    }
    let mut lake = vec![false; count];
    let mut river = vec![false; count];
    for &c in area.chains.iter().flatten().chain(area.outlets) {
        river[c] = true;
        levels[c] = run.rivers[c];
    }
    let mut fixed = river.clone();
    for &c in run.pinned {
        fixed[c] = true;
        levels[c] = run.rivers[c];
    }
    let free: Vec<usize> = (0..count)
        .filter(|&i| area.inside[i] && !fixed[i])
        .collect();
    let mut line = Line::new(area.window.cells);
    let mut held = vec![false; count];
    let mut start = levels.to_vec();
    let mut sediment = Sediment::new(count);
    let mut left = 0.0;
    for _ in 0..run.steps {
        if stop() {
            return None;
        }
        routing.route(area, levels, run.water, run.channel_water, run.seed);
        let (low, high) = free.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &i| {
            (lo.min(levels[i]), hi.max(levels[i]))
        });
        let depth = LAKE_DEPTH * (high - low).max(0.0);
        start.copy_from_slice(levels);
        // The implicit stream-power step, each cell after its receivers.
        for &i in &routing.order[routing.rivers..] {
            let i = i as usize;
            if fixed[i] {
                lake[i] = false;
                continue;
            }
            let lifted = levels[i] + dt * run.uplift[i];
            lake[i] = routing.filled[i] - levels[i] > depth;
            if lake[i] {
                levels[i] = lifted;
                continue;
            }
            let f = stream_power(run, &routing, i);
            let (mut sum, mut pull) = (0.0, 0.0);
            for link in routing.links(i) {
                let j = link.to as usize;
                let fj = f * link.weight / link.run;
                sum += fj;
                pull += fj * base(&routing, &lake, levels, j);
            }
            levels[i] = (lifted + pull) / (1.0 + sum);
        }
        left += deposit(
            area,
            run,
            &routing,
            &fixed,
            &river,
            &lake,
            &start,
            &mut sediment,
            levels,
        );
        for &i in &free {
            if !routing.is_routed(i) {
                levels[i] += dt * run.uplift[i];
            }
        }
        if run.diffusion > 0.0 {
            // Creep moves the ground of the hillslopes; the channels keep
            // their beds.
            for (i, kept) in held.iter_mut().enumerate() {
                *kept = fixed[i] || routing.channel[i];
            }
            let r = run.diffusion * dt;
            diffuse(area, &held, run.side, levels, r, &mut line);
        }
        if let Some(ceiling) = run.ceiling {
            for &i in &free {
                let deposits = &mut sediment.deposits;
                levels[i] = levels[i].min(ceiling[i] + deposits[i]);
                // The part of a deposit that erodes away does not let the
                // uplift rise above the ceiling later.
                deposits[i] = deposits[i].min((levels[i] - ceiling[i]).max(0.0));
            }
        }
        if let Some(top) = run.top {
            for &i in &free {
                levels[i] = levels[i].min(top[i]);
            }
        }
    }
    Some(left)
}

/// The stream power of a step at cell `i`: dt·K·A^m.
fn stream_power(run: &Evolution, routing: &Routing, i: usize) -> f64 {
    let k = if routing.channel[i] {
        run.erodibility
    } else {
        run.hill_erodibility
    };
    let k = k * run.rock.map_or(1.0, |r| r[i]);
    run.dt * k * routing.water[i].powf(AREA_EXPONENT)
}

/// The level of receiver `j` for the stream power: a lake is at its filled
/// level.
fn base(routing: &Routing, lake: &[bool], levels: &[f64], j: usize) -> f64 {
    if lake[j] {
        levels[j].max(routing.filled[j])
    } else {
        levels[j]
    }
}

/// The work data of `deposit`.
struct Sediment {
    /// The sediment that comes to each cell from upstream.
    load: Vec<f64>,
    /// The deposit of each cell in the run, for the ceiling.
    deposits: Vec<f64>,
    /// The rise of each cell by the deposits of other cells in this step.
    raised: Vec<f64>,
    floor: Vec<usize>,
    heights: Vec<f64>,
    areas: Vec<f64>,
}

impl Sediment {
    fn new(count: usize) -> Sediment {
        Sediment {
            load: vec![0.0; count],
            deposits: vec![0.0; count],
            raised: vec![0.0; count],
            floor: Vec::new(),
            heights: Vec::new(),
            areas: Vec::new(),
        }
    }
}

/// Sends the sediment of the step down the receivers, each cell before its
/// receivers. The load of a cell is the sediment from upstream and the
/// ground that the cell loses from `start` and its uplift. Its transport
/// capacity is C = dt·K·A^m · Σ w/L·(h − h_r) · A, the stream power times
/// the drop to the receivers times the water, so a graded channel carries
/// the erosion of its upstream area. A cell with more load than C keeps the
/// part g of the excess. The load and the capacity are amounts of one step.
/// A slope cell keeps its part, up to `slope_room`. A channel cell
/// spreads its deposit over the floor of its valley, up to the fill level of
/// the Deposit mode, and passes on the part that does not fit. A river cell
/// does the same, so its bed rises, but not above the river cell upstream.
/// Another fixed cell keeps none. Gives the sediment that leaves the area.
#[allow(clippy::too_many_arguments)]
fn deposit(
    area: &Area,
    run: &Evolution,
    routing: &Routing,
    fixed: &[bool],
    river: &[bool],
    lake: &[bool],
    start: &[f64],
    sediment: &mut Sediment,
    levels: &mut [f64],
) -> f64 {
    let keep = run.deposition;
    sediment.load.fill(0.0);
    sediment.raised.fill(0.0);
    let mut left = 0.0;
    for &i in routing.order.iter().rev() {
        let i = i as usize;
        let mut out = sediment.load[i];
        let a = run.cell_area[i];
        if !fixed[i] {
            let own = levels[i] - sediment.raised[i];
            out += a * (start[i] + run.dt * run.uplift[i] - own);
        }
        {
            let f = stream_power(run, routing, i);
            let drop: f64 = routing
                .links(i)
                .iter()
                .filter(|link| link.to != OUT)
                .map(|link| {
                    let j = link.to as usize;
                    link.weight / link.run * (levels[i] - base(routing, lake, levels, j))
                })
                .sum();
            let capacity = f * drop.max(0.0) * routing.water[i];
            if keep > 0.0 && out > capacity {
                let kept = keep * (out - capacity);
                if river[i] || (!fixed[i] && routing.channel[i]) {
                    out -= spread(area, run, routing, fixed, river, i, kept, sediment, levels);
                } else if !fixed[i] {
                    let rise = (kept / a).min(slope_room(area, routing, lake, levels, i));
                    if rise > 0.0 {
                        levels[i] += rise;
                        sediment.deposits[i] += rise;
                        out -= rise * a;
                    }
                }
            }
        }
        for link in routing.links(i) {
            if link.to == OUT {
                left += out * link.weight;
            } else {
                sediment.load[link.to as usize] += out * link.weight;
            }
        }
    }
    left
}

/// How far slope cell `i` can rise with its deposit: up to the lowest cell
/// that drains to it, so it does not rise above the slope that feeds it, and
/// in a lake up to the rim of the lake. A cell that no cell drains to has no
/// room.
fn slope_room(area: &Area, routing: &Routing, lake: &[bool], levels: &[f64], i: usize) -> f64 {
    let mut top = if lake[i] { routing.filled[i] } else { f64::MAX };
    let mut donors = false;
    for &j in area.window.neighbors(i).iter().filter(|&&j| j != NONE) {
        let j = j as usize;
        if routing.links(j).iter().any(|link| link.to as usize == i) {
            top = top.min(levels[j]);
            donors = true;
        }
    }
    if donors {
        (top - levels[i]).max(0.0)
    } else {
        0.0
    }
}

/// Spreads the deposit `volume` of channel cell `i` over the floor of its
/// valley, and gives the part that fits. The fill level is the level of the
/// Deposit mode: halfway from the bed to the lower of the two banks, where a
/// bank is the highest ground at one side, as far as the valley of the Carve
/// mode. The floor is the cell and the cells next to it across the valley
/// that are below the fill level. The floor fills to one flat level, at most
/// the fill level. A river cell rises no higher than the river cell that
/// drains to it, so the river keeps its fall.
#[allow(clippy::too_many_arguments)]
fn spread(
    area: &Area,
    run: &Evolution,
    routing: &Routing,
    fixed: &[bool],
    river: &[bool],
    i: usize,
    volume: f64,
    sediment: &mut Sediment,
    levels: &mut [f64],
) -> f64 {
    let window = area.window;
    let Some((step, reach, mut fill)) = fill_level(window, run, routing, levels, i) else {
        return 0.0;
    };
    if river[i] {
        for &j in window.neighbors(i).iter().filter(|&&j| j != NONE) {
            let j = j as usize;
            if river[j] && routing.links(j).iter().any(|link| link.to as usize == i) {
                fill = fill.min(levels[j]);
            }
        }
    }
    let floor = &mut sediment.floor;
    floor.clear();
    floor.push(i);
    for side in SIDES[step] {
        let mut at = i;
        for _ in 0..reach {
            let next = window.neighbors(at)[side];
            if next == NONE {
                break;
            }
            at = next as usize;
            if !area.inside[at] || fixed[at] || levels[at] >= fill {
                break;
            }
            floor.push(at);
        }
    }
    sediment.heights.clear();
    sediment.areas.clear();
    for &c in floor.iter() {
        sediment.heights.push(levels[c]);
        sediment.areas.push(run.cell_area[c]);
    }
    let flat = flat_level(&sediment.heights, &sediment.areas, fill, volume);
    let mut fitted = 0.0;
    for &c in floor.iter() {
        let rise = (flat - levels[c]).max(0.0);
        if rise > 0.0 {
            levels[c] += rise;
            sediment.deposits[c] += rise;
            if c != i {
                sediment.raised[c] += rise;
            }
            fitted += rise * run.cell_area[c];
        }
    }
    fitted
}

/// The fill level of channel cell `i`, with the place in `STEPS` of its
/// receiver and the reach of its banks in cells, or none if the cell has no
/// room.
fn fill_level(
    window: &Window,
    run: &Evolution,
    routing: &Routing,
    levels: &[f64],
    i: usize,
) -> Option<(usize, usize, f64)> {
    let to = routing.links(i).first()?.to;
    let near = window.neighbors(i);
    let step = near.iter().position(|&j| j == to).filter(|_| to != OUT)?;
    let reach = valley_reach(routing.water[i] / run.channel_water);
    let bed = levels[i];
    let bank = |side: usize| {
        let (mut top, mut at) = (f64::MIN, i);
        for _ in 0..reach {
            let next = window.neighbors(at)[side];
            if next == NONE {
                break;
            }
            at = next as usize;
            top = top.max(levels[at]);
        }
        top
    };
    let [a, b] = SIDES[step].map(bank);
    let rim = a.min(b);
    (rim > bed).then_some((step, reach, bed + 0.5 * (rim - bed)))
}

/// The flat level that holds `volume` over cells of `heights` and `areas`,
/// with the cells below it raised to it, at most `top`.
fn flat_level(heights: &[f64], areas: &[f64], top: f64, volume: f64) -> f64 {
    let mut order: Vec<usize> = (0..heights.len()).collect();
    order.sort_by(|&a, &b| heights[a].total_cmp(&heights[b]));
    let (mut area, mut sum) = (0.0, 0.0);
    for (k, &c) in order.iter().enumerate() {
        area += areas[c];
        sum += areas[c] * heights[c];
        let level = (volume + sum) / area;
        let next = order.get(k + 1).map_or(f64::MAX, |&n| heights[n]);
        if level <= next {
            return level.min(top);
        }
    }
    top
}

/// The work rows of `diffuse`.
struct Line {
    upper: Vec<f64>,
    rhs: Vec<f64>,
}

impl Line {
    fn new(side: usize) -> Line {
        Line {
            upper: vec![0.0; side],
            rhs: vec![0.0; side],
        }
    }
}

/// One step of diffusion with the diffusion number `r`, implicit along x
/// and then along y (a locally one-dimensional backward Euler step), so it
/// is stable at each `r`. The cells of `fixed` keep their levels. A cell
/// outside the area has its level in `outside`, or with none, takes no flux.
fn diffuse(
    area: &Area,
    fixed: &[bool],
    outside: Option<&[f64]>,
    levels: &mut [f64],
    r: f64,
    line: &mut Line,
) {
    let side = area.window.cells;
    let free = |i: usize| area.inside[i] && !fixed[i];
    let open = |i: usize| outside.is_some() || area.inside[i] || fixed[i];
    let level = |i: usize, levels: &[f64]| match outside {
        Some(o) if !area.inside[i] && !fixed[i] => o[i],
        _ => levels[i],
    };
    for along_x in [true, false] {
        let at = |row: usize, k: usize| {
            if along_x {
                row * side + k
            } else {
                k * side + row
            }
        };
        for row in 0..side {
            let mut k = 0;
            while k < side {
                if !free(at(row, k)) {
                    k += 1;
                    continue;
                }
                // A run of free cells from `a` to `b`, solved with the Thomas
                // algorithm. A river next to the run is a fixed level, and a
                // cell outside the area takes no flux.
                let a = k;
                while k < side && free(at(row, k)) {
                    k += 1;
                }
                let b = k;
                let mut lower = 0.0;
                for m in a..b {
                    let i = at(row, m);
                    let mut diag = 1.0;
                    let mut rhs = levels[i];
                    let left = m > 0 && open(at(row, m - 1));
                    let right = m + 1 < side && open(at(row, m + 1));
                    if left {
                        diag += r;
                        if m == a {
                            rhs += r * level(at(row, m - 1), levels);
                        }
                    }
                    if right {
                        diag += r;
                        if m + 1 == b {
                            rhs += r * level(at(row, m + 1), levels);
                        }
                    }
                    let upper = if m + 1 < b { -r } else { 0.0 };
                    let (prev_upper, prev) = if m > a {
                        (line.upper[m - 1], line.rhs[m - 1])
                    } else {
                        (0.0, 0.0)
                    };
                    let denom = diag - lower * prev_upper;
                    line.upper[m] = upper / denom;
                    line.rhs[m] = (rhs - lower * prev) / denom;
                    lower = -r;
                }
                levels[at(row, b - 1)] = line.rhs[b - 1];
                for m in (a..b - 1).rev() {
                    levels[at(row, m)] = line.rhs[m] - line.upper[m] * levels[at(row, m + 1)];
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: usize = 24;

    fn window(cells: usize) -> Window {
        Window {
            face: 0,
            x0: 0,
            y0: 0,
            cell: 1,
            cells,
            face_size: 4096,
        }
    }

    /// An area with a ring of outside cells, a main river down the middle
    /// column to `OUT`, and a tributary along one row that joins it.
    struct Scene {
        window: Window,
        inside: Vec<bool>,
        chains: Vec<Vec<usize>>,
        ends: Vec<u32>,
        levels: Vec<f64>,
        rivers: Vec<f64>,
        water: Vec<f64>,
    }

    impl Scene {
        fn new(n: usize) -> Scene {
            let index = |x: usize, y: usize| y * n + x;
            let inside = (0..n * n)
                .map(|i| {
                    let (x, y) = (i % n, i / n);
                    x > 0 && y > 0 && x < n - 1 && y < n - 1
                })
                .collect();
            let mid = n / 2;
            let main: Vec<usize> = (1..n - 1).rev().map(|y| index(mid, y)).collect();
            let tributary: Vec<usize> = (2..mid).map(|x| index(x, n / 3)).collect();
            let chains = vec![main, tributary];
            let ends = vec![OUT, index(mid, n / 3) as u32];
            // Bumpy ground that rises away from the outlet, with pits.
            let levels: Vec<f64> = (0..n * n)
                .map(|i| {
                    let (x, y) = (i % n, i / n);
                    let bump = f64::from(mix(i as u32 ^ 0x5eed)) / f64::from(u32::MAX);
                    0.5 * y as f64 + 0.3 * x.abs_diff(mid) as f64 + 4.0 * bump
                })
                .collect();
            let mut rivers = vec![0.0; n * n];
            for &c in chains.iter().flatten() {
                rivers[c] = 0.1 * (c / n) as f64;
            }
            let mut levels = levels;
            for &c in chains.iter().flatten() {
                levels[c] = rivers[c];
            }
            Scene {
                window: window(n),
                inside,
                chains,
                ends,
                levels,
                rivers,
                water: vec![1.0; n * n],
            }
        }

        fn area(&self) -> Area<'_> {
            Area {
                window: &self.window,
                inside: &self.inside,
                chains: &self.chains,
                ends: &self.ends,
                outlets: &[],
            }
        }

        fn route(&self, channel_water: f64) -> Routing {
            let mut routing = Routing::new(self.levels.len());
            routing.route(&self.area(), &self.levels, &self.water, channel_water, 7);
            routing
        }

        fn evolution(&self) -> Evolution<'_> {
            Evolution {
                rivers: &self.rivers,
                uplift: &self.water,
                water: &self.water,
                cell_area: &self.water,
                channel_water: 8.0,
                erodibility: 0.0,
                hill_erodibility: 0.0,
                deposition: 0.0,
                diffusion: 0.0,
                dt: 0.1,
                steps: 5,
                seed: 3,
                ceiling: None,
                top: None,
                side: None,
                pinned: &[],
                rock: None,
                channel_scale: None,
            }
        }
    }

    #[test]
    fn each_inside_cell_drains_to_a_river_end() {
        let scene = Scene::new(N);
        let routing = scene.route(8.0);
        let count = N * N;
        for i in (0..count).filter(|&i| scene.inside[i]) {
            assert!(routing.is_routed(i), "cell {i} is routed");
            for link in routing.links(i) {
                if link.to == OUT {
                    assert!(routing.is_river(i), "only a river leaves the area");
                } else {
                    let j = link.to as usize;
                    assert!(scene.inside[j], "cell {i} drains inside the area");
                    assert!(routing.rank[j] < routing.rank[i], "no cycles");
                }
            }
            let (mut c, mut steps) = (i as u32, 0);
            while c != OUT {
                c = routing.primary(c as usize).expect("a receiver");
                steps += 1;
                assert!(steps <= count, "the path ends");
            }
        }
    }

    #[test]
    fn an_outlet_takes_the_water_near_it() {
        let scene = Scene::new(N);
        let outlet = (N - 2) * N + 2;
        let area = Area {
            outlets: &[outlet],
            ..scene.area()
        };
        let mut routing = Routing::new(N * N);
        routing.route(&area, &scene.levels, &scene.water, 8.0, 7);
        assert!(routing.is_river(outlet));
        assert_eq!(routing.links(outlet)[0].to, OUT);
        let near = (N - 3) * N + 2;
        let (mut c, mut steps) = (near as u32, 0);
        while routing.primary(c as usize) != Some(OUT) {
            c = routing.primary(c as usize).unwrap();
            steps += 1;
            assert!(steps <= N * N);
        }
        assert!(c as usize == outlet || routing.is_river(c as usize));
    }

    #[test]
    fn the_water_at_the_ends_is_all_the_water() {
        let scene = Scene::new(N);
        let routing = scene.route(8.0);
        let ends: f64 = (0..N * N)
            .filter(|&i| routing.links(i).iter().any(|l| l.to == OUT))
            .map(|i| routing.water[i])
            .sum();
        let total: f64 = (0..N * N)
            .filter(|&i| scene.inside[i])
            .map(|i| scene.water[i])
            .sum();
        assert!((ends - total).abs() < 1e-9 * total, "{ends} vs {total}");
    }

    #[test]
    fn a_channel_cell_has_one_receiver() {
        let scene = Scene::new(N);
        let routing = scene.route(8.0);
        let (mut channels, mut spread) = (0, 0);
        for i in (0..N * N).filter(|&i| routing.is_routed(i)) {
            let links = routing.links(i);
            let sum: f64 = links.iter().map(|l| l.weight).sum();
            assert!((sum - 1.0).abs() < 1e-12, "the parts sum to 1");
            if routing.water[i] >= 8.0 {
                assert!(routing.channel[i]);
                assert_eq!(links.len(), 1, "cell {i} is a channel");
                channels += 1;
            }
            if links.len() > 1 {
                spread += 1;
            }
        }
        assert!(channels > 0 && spread > 0, "{channels} {spread}");
    }

    #[test]
    fn equal_inputs_give_equal_outputs() {
        let scene = Scene::new(N);
        let (a, b) = (scene.route(8.0), scene.route(8.0));
        assert_eq!(a.order, b.order);
        assert_eq!(a.filled, b.filled);
        assert_eq!(a.water, b.water);
        assert_eq!(a.links, b.links);
        let mut run = scene.evolution();
        run.erodibility = 0.5;
        run.hill_erodibility = 0.5;
        run.diffusion = 0.3;
        for deposition in [0.0, 0.5] {
            run.deposition = deposition;
            let (mut x, mut y) = (scene.levels.clone(), scene.levels.clone());
            let a = evolve(&scene.area(), &run, &mut x, &|| false).unwrap();
            let b = evolve(&scene.area(), &run, &mut y, &|| false).unwrap();
            assert_eq!(x, y);
            assert_eq!(a, b);
        }
    }

    /// The steps of `evolve` with no deposition: one pass of stream power
    /// and no sediment.
    fn plain_evolve(area: &Area, run: &Evolution, levels: &mut [f64]) {
        let count = levels.len();
        let mut routing = Routing::new(count);
        let mut lake = vec![false; count];
        let mut fixed = vec![false; count];
        for &c in area.chains.iter().flatten().chain(run.pinned) {
            fixed[c] = true;
            levels[c] = run.rivers[c];
        }
        let free: Vec<usize> = (0..count)
            .filter(|&i| area.inside[i] && !fixed[i])
            .collect();
        let mut line = Line::new(area.window.cells);
        for _ in 0..run.steps {
            routing.route(area, levels, run.water, run.channel_water, run.seed);
            let (low, high) = free.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &i| {
                (lo.min(levels[i]), hi.max(levels[i]))
            });
            let depth = LAKE_DEPTH * (high - low);
            for &i in &routing.order[routing.rivers..] {
                let i = i as usize;
                if fixed[i] {
                    continue;
                }
                let lifted = levels[i] + run.dt * run.uplift[i];
                lake[i] = routing.filled[i] - levels[i] > depth;
                if lake[i] {
                    levels[i] = lifted;
                    continue;
                }
                let k = if routing.channel[i] {
                    run.erodibility
                } else {
                    run.hill_erodibility
                };
                let f = run.dt * k * routing.water[i].powf(AREA_EXPONENT);
                let (mut sum, mut pull) = (0.0, 0.0);
                for link in routing.links(i) {
                    let j = link.to as usize;
                    let base = if lake[j] {
                        levels[j].max(routing.filled[j])
                    } else {
                        levels[j]
                    };
                    let fj = f * link.weight / link.run;
                    sum += fj;
                    pull += fj * base;
                }
                levels[i] = (lifted + pull) / (1.0 + sum);
            }
            let held: Vec<bool> = (0..count).map(|i| fixed[i] || routing.channel[i]).collect();
            diffuse(
                area,
                &held,
                run.side,
                levels,
                run.diffusion * run.dt,
                &mut line,
            );
            if let Some(ceiling) = run.ceiling {
                for &i in &free {
                    levels[i] = levels[i].min(ceiling[i]);
                }
            }
        }
    }

    #[test]
    fn with_no_deposition_the_step_has_no_sediment() {
        let mut scene = Scene::new(N);
        scene.levels[16 * N + 6] = -10.0;
        let mut run = scene.evolution();
        run.erodibility = 0.5;
        run.hill_erodibility = 0.2;
        run.diffusion = 0.3;
        let ceiling: Vec<f64> = scene.levels.iter().map(|&l| l + 0.3).collect();
        run.ceiling = Some(&ceiling);
        let mut want = scene.levels.clone();
        plain_evolve(&scene.area(), &run, &mut want);
        let mut levels = scene.levels.clone();
        evolve(&scene.area(), &run, &mut levels, &|| false).unwrap();
        assert_eq!(levels, want);
    }

    /// The levels of `scene` after `evolve` with erosion, deposition `g`,
    /// no uplift, no diffusion, and no ceiling, and the sediment that
    /// leaves.
    fn deposit(scene: &Scene, g: f64, steps: usize) -> (Vec<f64>, f64) {
        deposit_with(scene, g, steps, None)
    }

    fn deposit_with(
        scene: &Scene,
        g: f64,
        steps: usize,
        channel_scale: Option<&[f64]>,
    ) -> (Vec<f64>, f64) {
        let none = vec![0.0; N * N];
        let mut run = scene.evolution();
        run.channel_scale = channel_scale;
        run.uplift = &none;
        run.erodibility = 0.5;
        run.hill_erodibility = 0.2;
        run.deposition = g;
        run.steps = steps;
        let mut levels = scene.levels.clone();
        let left = evolve(&scene.area(), &run, &mut levels, &|| false).unwrap();
        (levels, left)
    }

    #[test]
    fn the_sediment_that_leaves_is_the_ground_that_goes() {
        let scene = Scene::new(N);
        let (levels, left) = deposit(&scene, 0.5, 10);
        let (mut eroded, mut deposited) = (0.0, 0.0);
        for (&new, &old) in levels.iter().zip(&scene.levels) {
            eroded += (old - new).max(0.0);
            deposited += (new - old).max(0.0);
        }
        assert!(deposited > 0.0);
        let error = (eroded - deposited - left).abs();
        assert!(error < 0.01 * eroded, "{eroded} = {deposited} + {left}");
    }

    #[test]
    fn a_channel_deposit_spreads_flat_below_its_fill_level() {
        let scene = Scene::new(N);
        let mut run = scene.evolution();
        run.deposition = 1.0;
        let routing = scene.route(run.channel_water);
        let channels: Vec<usize> = (0..N * N)
            .filter(|&i| routing.channel[i] && !routing.is_river(i) && scene.inside[i])
            .collect();
        let fixed = vec![false; N * N];
        let mut spread_some = false;
        for &i in &channels {
            let Some((_, _, fill)) = fill_level(&scene.window, &run, &routing, &scene.levels, i)
            else {
                continue;
            };
            for volume in [0.5, 1e6] {
                let mut levels = scene.levels.clone();
                let mut sediment = Sediment::new(N * N);
                let fitted = spread(
                    &scene.area(),
                    &run,
                    &routing,
                    &fixed,
                    &fixed,
                    i,
                    volume,
                    &mut sediment,
                    &mut levels,
                );
                let mut rises = 0.0;
                let mut flat = None;
                for c in (0..N * N).filter(|&c| levels[c] != scene.levels[c]) {
                    rises += levels[c] - scene.levels[c];
                    assert!(levels[c] <= fill, "cell {c} is above the fill level");
                    let level = *flat.get_or_insert(levels[c]);
                    assert_eq!(levels[c], level, "the floor is flat");
                }
                assert!((rises - fitted).abs() <= 1e-9 * volume, "{rises} {fitted}");
                assert!(fitted <= volume * (1.0 + 1e-12));
                spread_some |= fitted > 0.0;
            }
        }
        assert!(spread_some);
    }

    #[test]
    fn a_slope_deposit_stays_below_the_slope_above_it() {
        let mut scene = Scene::new(N);
        scene.levels[16 * N + 6] = -10.0;
        let routing = scene.route(8.0);
        let lake: Vec<bool> = (0..N * N)
            .map(|i| routing.filled[i] > scene.levels[i])
            .collect();
        let mut room = 0;
        for i in (0..N * N).filter(|&i| routing.is_routed(i) && !routing.channel[i]) {
            let top =
                scene.levels[i] + slope_room(&scene.area(), &routing, &lake, &scene.levels, i);
            for &j in scene.window.neighbors(i).iter().filter(|&&j| j != NONE) {
                if routing.links(j as usize).iter().any(|l| l.to as usize == i) {
                    assert!(top <= scene.levels[j as usize].max(scene.levels[i]) + 1e-9);
                }
            }
            if lake[i] {
                assert!(top <= routing.filled[i].max(scene.levels[i]) + 1e-9);
            }
            room += usize::from(top > scene.levels[i]);
        }
        assert!(room > 0);
    }

    #[test]
    fn a_deposit_makes_no_knob() {
        let scene = Scene::new(N);
        let knobs = |levels: &[f64]| -> Vec<usize> {
            (0..N * N)
                .filter(|&i| scene.inside[i])
                .filter(|&i| {
                    let near = scene.window.neighbors(i);
                    let near = near.iter().filter(|&&j| j != NONE);
                    near.map(|&j| levels[j as usize]).all(|l| l < levels[i])
                })
                .collect()
        };
        // Some cells need far more water to be a channel, so a channel can
        // drain into a slope cell.
        let scale: Vec<f64> = (0..N * N)
            .map(|i| if i % 3 == 0 { 1000.0 } else { 1.0 })
            .collect();
        for steps in [1, 10] {
            let (plain, _) = deposit_with(&scene, 0.0, steps, Some(&scale));
            let (levels, _) = deposit_with(&scene, 1.0, steps, Some(&scale));
            let before = knobs(&plain);
            for i in knobs(&levels) {
                assert!(before.contains(&i), "the deposit makes a knob at cell {i}");
            }
        }
    }

    #[test]
    fn deposition_raises_the_ground_and_the_rivers_keep_their_fall() {
        let scene = Scene::new(N);
        let (plain, plain_left) = deposit(&scene, 0.0, 10);
        let (levels, left) = deposit(&scene, 1.0, 10);
        assert!(left < plain_left, "{left} and {plain_left}");
        assert!((0..N * N).any(|i| levels[i] > plain[i]));
        for chain in &scene.chains {
            for &c in chain {
                assert!(levels[c] >= scene.rivers[c]);
            }
            for pair in chain.windows(2) {
                assert!(levels[pair[1]] <= levels[pair[0]]);
            }
        }
    }

    #[test]
    fn a_river_bed_rises_no_higher_than_the_river_upstream() {
        let scene = Scene::new(N);
        let mut run = scene.evolution();
        run.deposition = 1.0;
        let routing = scene.route(run.channel_water);
        let mut river = vec![false; N * N];
        for &c in scene.chains.iter().flatten() {
            river[c] = true;
        }
        let mut rose = false;
        for &i in scene.chains.iter().flatten() {
            let mut levels = scene.levels.clone();
            let mut sediment = Sediment::new(N * N);
            spread(
                &scene.area(),
                &run,
                &routing,
                &river,
                &river,
                i,
                1e6,
                &mut sediment,
                &mut levels,
            );
            rose |= levels[i] > scene.levels[i];
            for chain in &scene.chains {
                for pair in chain.windows(2) {
                    assert!(
                        levels[pair[1]] <= levels[pair[0]],
                        "the river keeps its fall"
                    );
                }
            }
        }
        assert!(rose);
    }

    #[test]
    fn a_pit_drains_over_its_spill() {
        let mut scene = Scene::new(N);
        let pit = 16 * N + 6;
        scene.levels[pit] = -10.0;
        let routing = scene.route(8.0);
        let spill = scene
            .window
            .neighbors(pit)
            .iter()
            .map(|&j| scene.levels[j as usize])
            .fold(f64::MAX, f64::min);
        assert!(routing.filled[pit] > spill, "the pit fills over its spill");
        assert!(routing.filled[pit] > scene.levels[pit]);
        assert!(routing.primary(pit).is_some());
        for i in (0..N * N).filter(|&i| routing.is_routed(i)) {
            assert!(routing.filled[i] >= scene.levels[i]);
        }
    }

    #[test]
    fn uplift_with_no_erosion_raises_the_area() {
        let scene = Scene::new(N);
        let run = scene.evolution();
        let mut levels = scene.levels.clone();
        evolve(&scene.area(), &run, &mut levels, &|| false).unwrap();
        for (i, (&new, &old)) in levels.iter().zip(&scene.levels).enumerate() {
            let river = scene.chains.iter().flatten().any(|&c| c == i);
            let want = if scene.inside[i] && !river {
                old + 0.5
            } else {
                old
            };
            assert!((new - want).abs() < 1e-12, "cell {i}");
        }
    }

    #[test]
    fn a_ceiling_lets_the_area_only_go_down() {
        let scene = Scene::new(N);
        let mut run = scene.evolution();
        run.erodibility = 0.5;
        run.hill_erodibility = 0.5;
        run.diffusion = 0.3;
        run.ceiling = Some(&scene.levels);
        let mut levels = scene.levels.clone();
        evolve(&scene.area(), &run, &mut levels, &|| false).unwrap();
        for (i, (&new, &old)) in levels.iter().zip(&scene.levels).enumerate() {
            assert!(new <= old, "cell {i}");
        }
        for &c in scene.chains.iter().flatten() {
            assert_eq!(levels[c], scene.rivers[c]);
        }
        assert!((0..N * N).any(|i| levels[i] < scene.levels[i]));
    }

    #[test]
    fn a_stop_ends_the_run() {
        let scene = Scene::new(N);
        let mut levels = scene.levels.clone();
        assert!(evolve(&scene.area(), &scene.evolution(), &mut levels, &|| true).is_none());
    }

    #[test]
    fn the_evolution_drains_each_cell_downhill() {
        let scene = Scene::new(N);
        let mut run = scene.evolution();
        run.erodibility = 1.0;
        run.hill_erodibility = 1.0;
        run.dt = 2.0;
        run.steps = 300;
        let mut levels = scene.levels.clone();
        evolve(&scene.area(), &run, &mut levels, &|| false).unwrap();
        let mut routing = Routing::new(N * N);
        routing.route(&scene.area(), &levels, &scene.water, 8.0, 3);
        for i in (0..N * N).filter(|&i| scene.inside[i] && !routing.is_river(i)) {
            let r = routing.primary(i).unwrap() as usize;
            assert!(levels[i] > levels[r], "cell {i} is above its receiver");
            assert_eq!(routing.filled[i], levels[i], "cell {i} is in no pit");
        }
    }

    /// Run with `--release --ignored --nocapture` for the time of a route
    /// of `WINDOW_CELLS` cells.
    #[test]
    #[ignore]
    fn manual_route_time_at_the_full_size() {
        let n = crate::flow::WINDOW_CELLS;
        let scene = Scene::new(n);
        let mut routing = Routing::new(n * n);
        for _ in 0..3 {
            let start = std::time::Instant::now();
            routing.route(&scene.area(), &scene.levels, &scene.water, 64.0, 1);
            eprintln!("route of {n}x{n}: {:?}", start.elapsed());
        }
    }
}
