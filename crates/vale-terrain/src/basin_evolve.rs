//! The landscape evolution of the basin brush.
//!
//! `Area::route` sends the water of each cell of an area to the rivers of
//! the area, and `evolve` changes the cells with uplift, stream-power
//! erosion, deposition, and hillslope diffusion: dh/dt = U − K·A^m·S +
//! D∇²h, with n = 1.
//!
//! The erosion is the implicit step of Braun and Willett (2013), with the
//! weights of the receivers. The sediment of each step goes down the
//! receivers, and a cell with more sediment than its transport capacity
//! keeps a small part of the excess (Musgrave, Kolb, and Mace 1989; Mei,
//! Decaudin, and Hu 2007).

use crate::basin::AREA_EXPONENT;
use crate::flow::{Grid, NONE, OUT, Routing, SIDES, Window, route_noise, valley_reach};
use crate::par;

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

impl Area<'_> {
    /// The seeds of a route: the chain cells, and then the outlets with
    /// `OUT`.
    pub(crate) fn seeds(&self) -> Vec<(usize, u32)> {
        let mut seeds = Vec::new();
        for (chain, &end) in self.chains.iter().zip(self.ends) {
            for (k, &c) in chain.iter().enumerate() {
                seeds.push((c, chain.get(k + 1).map_or(end, |&next| next as u32)));
            }
        }
        seeds.extend(self.outlets.iter().map(|&c| (c, OUT)));
        seeds
    }

    /// Routes the water of the area over `levels`, as `Routing::route`
    /// does.
    #[cfg(test)]
    pub(crate) fn route(
        &self,
        routing: &mut Routing,
        levels: &[f64],
        water: &[f64],
        channel_water: f64,
        seed: u32,
    ) {
        let seeds = self.seeds();
        routing.route(
            self,
            self.inside,
            &seeds,
            levels,
            water,
            channel_water,
            seed,
        );
    }
}

/// Routes the water of `area` from `seeds` over `levels` plus the noise of
/// the flow of `branching`, as `Routing::route` does. The filled levels are
/// those of `levels`, so a pit of the noise is not a lake.
#[allow(clippy::too_many_arguments)]
pub(crate) fn route_branching(
    area: &Area,
    routing: &mut Routing,
    seeds: &[(usize, u32)],
    levels: &[f64],
    (noise, branching): (&[f32], f64),
    water: &[f64],
    channel_water: f64,
    seed: u32,
) {
    if branching <= 0.0 {
        routing.route(area, area.inside, seeds, levels, water, channel_water, seed);
        return;
    }
    let routed = route_noise(area, levels, noise, branching);
    routing.route(
        area,
        area.inside,
        seeds,
        &routed,
        water,
        channel_water,
        seed,
    );
    routing.refill(area, area.inside, levels);
}

/// The key of a cell of an area is its place in the window.
impl Grid for Area<'_> {
    fn neighbors(&self, i: usize) -> [u32; 8] {
        self.window.neighbors(i)
    }

    fn key(&self, i: usize) -> u32 {
        i as u32
    }

    fn solid_angle(&self, i: usize) -> f64 {
        self.window.solid_angle(i)
    }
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
    /// The noise of the flow of each cell, and the branching from 0 to 1.
    /// The water follows the levels plus the noise.
    pub(crate) noise: &'a [f32],
    pub(crate) branching: f64,
}

impl Evolution<'_> {
    fn valley(&self) -> Valley<'_> {
        Valley {
            cell_area: self.cell_area,
            channel_water: self.channel_water,
        }
    }
}

/// The cells of the valley floors of `spread`: the area of each cell, and
/// the water of a channel, as for `Routing::route`.
pub(crate) struct Valley<'a> {
    pub(crate) cell_area: &'a [f64],
    pub(crate) channel_water: f64,
}

/// Runs the steps of the evolution on the inside cells of `levels`. The
/// river cells take their fixed levels. Gives the volume of the sediment
/// that leaves the area, in cell areas times levels, or `None` if `stop`
/// is true before a step.
///
/// `routing` gives the memory for the flow and the factors of the channel
/// water. With `routed`, it is the flow on the levels at the start.
pub(crate) fn evolve(
    area: &Area,
    run: &Evolution,
    mut routing: Routing,
    routed: bool,
    levels: &mut [f64],
    stop: &dyn Fn() -> bool,
) -> Option<f64> {
    let count = levels.len();
    let dt = run.dt;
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
    let creep = (run.diffusion > 0.0).then(|| Creep::new(area, run.side));
    let mut held = fixed.clone();
    let mut power = vec![0.0; count];
    let mut start = vec![0.0; count];
    let mut sediment = Sediment::new(count);
    let mut left = 0.0;
    let seeds = area.seeds();
    for step in 0..run.steps {
        if stop() {
            return None;
        }
        let (water, channel) = (run.water, run.channel_water);
        let noise = (run.noise, run.branching);
        if step > 0 || !routed {
            route_branching(
                area,
                &mut routing,
                &seeds,
                levels,
                noise,
                water,
                channel,
                run.seed,
            );
        }
        let (low, high) = free.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &i| {
            (lo.min(levels[i]), hi.max(levels[i]))
        });
        let depth = LAKE_DEPTH * (high - low).max(0.0);
        for (start, &i) in start.iter_mut().zip(&routing.order) {
            *start = levels[i as usize];
        }
        par::fill(&mut power[..routing.order.len()], |k| {
            stream_power(run, &routing, routing.order[k] as usize)
        });
        // The implicit stream-power step, each cell after its receivers.
        for (k, &i) in routing.order.iter().enumerate().skip(routing.rivers) {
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
            let f = power[k];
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
            &power,
            &mut sediment,
            levels,
        );
        for &i in &free {
            if !routing.is_routed(i) {
                levels[i] += dt * run.uplift[i];
            }
        }
        if let Some(creep) = &creep {
            // Creep moves the ground of the hillslopes; the channels keep
            // their beds.
            for &i in &free {
                held[i] = routing.channel[i];
            }
            creep.step(&held, levels, run.diffusion * dt);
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
pub(crate) struct Sediment {
    /// The sediment that comes to each cell from upstream.
    pub(crate) load: Vec<f64>,
    /// The deposit of each cell in the run, for the ceiling.
    deposits: Vec<f64>,
    /// The rise of each cell by the deposits of other cells in this step.
    pub(crate) raised: Vec<f64>,
    /// The lowest level of the cells that drain to each cell, when the
    /// sediment of each one went on. It is stale if one of them rose later.
    donors: Vec<f64>,
    stale: Vec<bool>,
    floor: Vec<usize>,
    heights: Vec<f64>,
    areas: Vec<f64>,
}

impl Sediment {
    pub(crate) fn new(count: usize) -> Sediment {
        Sediment {
            load: vec![0.0; count],
            deposits: vec![0.0; count],
            raised: vec![0.0; count],
            donors: vec![f64::INFINITY; count],
            stale: vec![false; count],
            floor: Vec::new(),
            heights: Vec::new(),
            areas: Vec::new(),
        }
    }

    /// Makes the cells of `order` ready for a new step.
    fn clear(&mut self, order: &[u32]) {
        for &i in order {
            let i = i as usize;
            self.load[i] = 0.0;
            self.raised[i] = 0.0;
            self.donors[i] = f64::INFINITY;
            self.stale[i] = false;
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
    power: &[f64],
    sediment: &mut Sediment,
    levels: &mut [f64],
) -> f64 {
    let keep = run.deposition;
    sediment.clear(&routing.order);
    let mut left = 0.0;
    for (k, &i) in routing.order.iter().enumerate().rev() {
        let i = i as usize;
        let mut out = sediment.load[i];
        let a = run.cell_area[i];
        if !fixed[i] {
            let own = levels[i] - sediment.raised[i];
            out += a * (start[k] + run.dt * run.uplift[i] - own);
        }
        {
            let f = power[k];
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
                    let inside = area.inside;
                    let valley = run.valley();
                    out -= spread(
                        area, inside, &valley, routing, fixed, river, i, kept, sediment, levels,
                    );
                } else if !fixed[i] {
                    let donors = if sediment.stale[i] {
                        lowest_donor(area, routing, levels, i)
                    } else {
                        sediment.donors[i]
                    };
                    let rim = if lake[i] { routing.filled[i] } else { f64::MAX };
                    let rise = (kept / a).min(slope_room(donors, rim, levels[i]));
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
                let j = link.to as usize;
                sediment.load[j] += out * link.weight;
                sediment.donors[j] = sediment.donors[j].min(levels[i]);
            }
        }
    }
    left
}

/// How far a slope cell at `level` can rise with its deposit: up to the
/// lowest cell that drains to it, so it does not rise above the slope that
/// feeds it, and in a lake up to the rim of the lake. A cell that no cell
/// drains to has no room.
fn slope_room(donors: f64, rim: f64, level: f64) -> f64 {
    if donors.is_finite() {
        (rim.min(donors) - level).max(0.0)
    } else {
        0.0
    }
}

/// The lowest level of the cells that drain to cell `i`. Infinite: no cell
/// drains to it.
fn lowest_donor(area: &Area, routing: &Routing, levels: &[f64], i: usize) -> f64 {
    (area.window.neighbors(i).iter().filter(|&&j| j != NONE))
        .filter(|&&j| (routing.links(j as usize).iter()).any(|link| link.to as usize == i))
        .fold(f64::INFINITY, |low, &j| low.min(levels[j as usize]))
}

/// Spreads the deposit `volume` of channel cell `i` over the floor of its
/// valley, and gives the part that fits. The fill level is the level of the
/// Deposit mode: halfway from the bed to the lower of the two banks, where a
/// bank is the highest ground at one side, as far as the valley of the Carve
/// mode. The floor is the cell and the cells next to it across the valley
/// that are below the fill level. The floor fills to one flat level, at most
/// the fill level. A cell of `river` rises no higher than the river cell
/// that drains to it, so the river keeps its fall. `river` can be empty.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spread(
    grid: &impl Grid,
    inside: &[bool],
    run: &Valley,
    routing: &Routing,
    fixed: &[bool],
    river: &[bool],
    i: usize,
    volume: f64,
    sediment: &mut Sediment,
    levels: &mut [f64],
) -> f64 {
    let Some((step, reach, mut fill)) = fill_level(grid, run, routing, levels, i) else {
        return 0.0;
    };
    let is_river = |c: usize| river.get(c).copied().unwrap_or(false);
    if is_river(i) {
        for &j in grid.neighbors(i).iter().filter(|&&j| j != NONE) {
            let j = j as usize;
            if is_river(j) && routing.links(j).iter().any(|link| link.to as usize == i) {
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
            let next = grid.neighbors(at)[side];
            if next == NONE {
                break;
            }
            at = next as usize;
            if !inside[at] || fixed[at] || levels[at] >= fill {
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
                for link in routing.links(c).iter().filter(|link| link.to != OUT) {
                    sediment.stale[link.to as usize] = true;
                }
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
    grid: &impl Grid,
    run: &Valley,
    routing: &Routing,
    levels: &[f64],
    i: usize,
) -> Option<(usize, usize, f64)> {
    let to = routing.links(i).first()?.to;
    let near = grid.neighbors(i);
    let step = near.iter().position(|&j| j == to).filter(|_| to != OUT)?;
    let reach = valley_reach(routing.water[i] / run.channel_water);
    let bed = levels[i];
    let bank = |side: usize| {
        let (mut top, mut at) = (f64::MIN, i);
        for _ in 0..reach {
            let next = grid.neighbors(at)[side];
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

/// The number of cells of one part of the diffusion. A thread solves one part
/// at a time.
const CREEP_PART: usize = 16_384;

/// The lines of cells along one axis that cross the area. A line has the
/// cells of the area, the cells between them, and one more cell at each end.
struct Axis {
    cells: Vec<u32>,
    /// The end of each line in `cells`.
    ends: Vec<usize>,
    inside: Vec<bool>,
    outside: Option<Vec<f64>>,
}

/// The diffusion of a run, along x and along y.
struct Creep([Axis; 2]);

impl Creep {
    fn new(area: &Area, outside: Option<&[f64]>) -> Creep {
        let side = area.window.cells;
        Creep([(1, side), (side, 1)].map(|(step, across)| {
            let (mut cells, mut ends) = (Vec::new(), Vec::new());
            for line in 0..side {
                let at = |k: usize| line * across + k * step;
                let Some(first) = (0..side).position(|k| area.inside[at(k)]) else {
                    continue;
                };
                let last = (0..side).rfind(|&k| area.inside[at(k)]).unwrap_or(first);
                let line = first.saturating_sub(1)..=(last + 1).min(side - 1);
                cells.extend(line.map(|k| at(k) as u32));
                ends.push(cells.len());
            }
            Axis {
                inside: cells.iter().map(|&c| area.inside[c as usize]).collect(),
                outside: outside.map(|o| cells.iter().map(|&c| o[c as usize]).collect()),
                cells,
                ends,
            }
        }))
    }

    /// One step of diffusion with the diffusion number `r`, implicit along x
    /// and then along y (a locally one-dimensional backward Euler step), so
    /// it is stable at each `r`. The cells of `fixed` keep their levels. A
    /// cell outside the area has its level in `outside`, or with none, takes
    /// no flux.
    fn step(&self, fixed: &[bool], levels: &mut [f64], r: f64) {
        for axis in &self.0 {
            axis.diffuse(fixed, levels, r);
        }
    }
}

impl Axis {
    fn diffuse(&self, fixed: &[bool], levels: &mut [f64], r: f64) {
        // Each part has whole lines.
        let parts = self.cells.len().div_ceil(CREEP_PART).max(1);
        let cut = |part: usize| self.ends.len() * part / parts;
        let from = |line: usize| if line == 0 { 0 } else { self.ends[line - 1] };
        let start: &[f64] = levels;
        let solved = par::tasks(parts, |part| {
            let lines = cut(part)..cut(part + 1);
            let first = from(lines.start);
            let cells = &self.cells[first..from(lines.end)];
            let mut own: Vec<f64> = cells.iter().map(|&c| start[c as usize]).collect();
            let held: Vec<bool> = cells.iter().map(|&c| fixed[c as usize]).collect();
            let mut work = (vec![0.0; own.len()], vec![0.0; own.len()]);
            for line in lines {
                let (a, b) = (from(line), from(line + 1));
                diffuse_row(
                    &self.inside[a..b],
                    &held[a - first..b - first],
                    self.outside.as_ref().map(|o| &o[a..b]),
                    &mut own[a - first..b - first],
                    r,
                    (&mut work.0, &mut work.1),
                );
            }
            own
        });
        for (&c, level) in self.cells.iter().zip(solved.into_iter().flatten()) {
            levels[c as usize] = level;
        }
    }
}

/// One step of diffusion along a row of cells. `work` holds two rows for the
/// solution.
fn diffuse_row(
    inside: &[bool],
    fixed: &[bool],
    outside: Option<&[f64]>,
    levels: &mut [f64],
    r: f64,
    (upper, solved): (&mut [f64], &mut [f64]),
) {
    let side = levels.len();
    let free = |k: usize| inside[k] && !fixed[k];
    let open = |k: usize| outside.is_some() || inside[k] || fixed[k];
    let level = |k: usize, levels: &[f64]| match outside {
        Some(o) if !inside[k] && !fixed[k] => o[k],
        _ => levels[k],
    };
    let mut k = 0;
    while k < side {
        if !free(k) {
            k += 1;
            continue;
        }
        // A run of free cells from `a` to `b`, solved with the Thomas
        // algorithm. A river next to the run is a fixed level, and a cell
        // outside the area takes no flux.
        let a = k;
        while k < side && free(k) {
            k += 1;
        }
        let b = k;
        let mut lower = 0.0;
        for m in a..b {
            let mut diag = 1.0;
            let mut rhs = levels[m];
            if m > 0 && open(m - 1) {
                diag += r;
                if m == a {
                    rhs += r * level(m - 1, levels);
                }
            }
            if m + 1 < side && open(m + 1) {
                diag += r;
                if m + 1 == b {
                    rhs += r * level(m + 1, levels);
                }
            }
            let next = if m + 1 < b { -r } else { 0.0 };
            let (prev_upper, prev) = if m > a {
                (upper[m - 1], solved[m - 1])
            } else {
                (0.0, 0.0)
            };
            let denom = diag - lower * prev_upper;
            upper[m] = next / denom;
            solved[m] = (rhs - lower * prev) / denom;
            lower = -r;
        }
        levels[b - 1] = solved[b - 1];
        for m in (a..b - 1).rev() {
            levels[m] = solved[m] - upper[m] * levels[m + 1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::mix;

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
            let area = self.area();
            area.route(&mut routing, &self.levels, &self.water, channel_water, 7);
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
                noise: &[],
                branching: 0.0,
            }
        }
    }

    /// Runs `evolve` from the levels, with no flow before it.
    fn run_all(
        area: &Area,
        run: &Evolution,
        levels: &mut [f64],
        stop: &dyn Fn() -> bool,
    ) -> Option<f64> {
        evolve(area, run, Routing::new(levels.len()), false, levels, stop)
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
        area.route(&mut routing, &scene.levels, &scene.water, 8.0, 7);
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
        assert!((0..N * N).all(|i| a.links(i) == b.links(i)));
        let mut run = scene.evolution();
        run.erodibility = 0.5;
        run.hill_erodibility = 0.5;
        run.diffusion = 0.3;
        for deposition in [0.0, 0.5] {
            run.deposition = deposition;
            let (mut x, mut y) = (scene.levels.clone(), scene.levels.clone());
            let a = run_all(&scene.area(), &run, &mut x, &|| false).unwrap();
            let b = run_all(&scene.area(), &run, &mut y, &|| false).unwrap();
            assert_eq!(x, y);
            assert_eq!(a, b);
        }
    }

    /// The levels of fixed evolutions are those of a known run, bit for bit.
    #[test]
    fn the_levels_of_an_evolution_are_unchanged() {
        let scene = Scene::new(N);
        let mut run = scene.evolution();
        run.erodibility = 0.5;
        run.hill_erodibility = 0.2;
        run.diffusion = 0.3;
        run.steps = 20;
        let mut hashes = Vec::new();
        for (deposition, seed) in [(0.0, 3), (0.5, 3), (0.5, 11)] {
            run.deposition = deposition;
            run.seed = seed;
            let mut levels = scene.levels.clone();
            let left = run_all(&scene.area(), &run, &mut levels, &|| false).unwrap();
            let mut hash = 0xcbf2_9ce4_8422_2325_u64;
            for v in levels.iter().chain([&left]) {
                hash = (hash ^ v.to_bits()).wrapping_mul(0x100_0000_01b3);
            }
            hashes.push(hash);
        }
        let want = [
            0x7480_4288_cd06_cf57,
            0xd229_b416_38f0_cdff,
            0x4b66_29ad_5b98_4d35,
        ];
        assert_eq!(hashes, want);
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
        let creep = Creep::new(area, run.side);
        for _ in 0..run.steps {
            area.route(&mut routing, levels, run.water, run.channel_water, run.seed);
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
            creep.step(&held, levels, run.diffusion * run.dt);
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
        run_all(&scene.area(), &run, &mut levels, &|| false).unwrap();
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
        run.uplift = &none;
        run.erodibility = 0.5;
        run.hill_erodibility = 0.2;
        run.deposition = g;
        run.steps = steps;
        let mut levels = scene.levels.clone();
        let mut routing = Routing::new(N * N);
        routing.channel_scale = channel_scale.unwrap_or(&[]).to_vec();
        let go = &|| false;
        let left = evolve(&scene.area(), &run, routing, false, &mut levels, go).unwrap();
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
            let Some((_, _, fill)) =
                fill_level(&scene.window, &run.valley(), &routing, &scene.levels, i)
            else {
                continue;
            };
            for volume in [0.5, 1e6] {
                let mut levels = scene.levels.clone();
                let mut sediment = Sediment::new(N * N);
                let fitted = spread(
                    &scene.area(),
                    &scene.inside,
                    &run.valley(),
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
            let donors = lowest_donor(&scene.area(), &routing, &scene.levels, i);
            let rim = if lake[i] { routing.filled[i] } else { f64::MAX };
            let top = scene.levels[i] + slope_room(donors, rim, scene.levels[i]);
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
                &scene.inside,
                &run.valley(),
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
        run_all(&scene.area(), &run, &mut levels, &|| false).unwrap();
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
        run_all(&scene.area(), &run, &mut levels, &|| false).unwrap();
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
        assert!(run_all(&scene.area(), &scene.evolution(), &mut levels, &|| true).is_none());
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
        run_all(&scene.area(), &run, &mut levels, &|| false).unwrap();
        let mut routing = Routing::new(N * N);
        scene
            .area()
            .route(&mut routing, &levels, &scene.water, 8.0, 3);
        for i in (0..N * N).filter(|&i| scene.inside[i] && !routing.is_river(i)) {
            let r = routing.primary(i).unwrap() as usize;
            assert!(levels[i] > levels[r], "cell {i} is above its receiver");
            assert_eq!(routing.filled[i], levels[i], "cell {i} is in no pit");
        }
    }

    #[test]
    fn the_noise_of_branching_makes_no_lake() {
        let scene = Scene::new(N);
        let area = scene.area();
        let noise: Vec<f32> = (0..N * N)
            .map(|i| (f64::from(mix(i as u32 ^ 0xb0a7)) / f64::from(u32::MAX) * 2.0 - 1.0) as f32)
            .collect();
        let mut routing = Routing::new(N * N);
        let (levels, water) = (&scene.levels, &scene.water);
        let seeds = area.seeds();
        let noise = (&noise[..], 1.0);
        route_branching(&area, &mut routing, &seeds, levels, noise, water, 8.0, 7);
        assert_eq!(routing.filled, scene.route(8.0).filled);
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
            let area = scene.area();
            area.route(&mut routing, &scene.levels, &scene.water, 64.0, 1);
            eprintln!("route of {n}x{n}: {:?}", start.elapsed());
        }
    }
}
