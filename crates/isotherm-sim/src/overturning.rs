//! The overturning circulation of the sea: deep water sinks at the coldest
//! open water of each hemisphere, flows back at depth, and rises through
//! the whole sea. In the mixed layer, the water flows from where it rises
//! to where it sinks.

use isotherm_fields::{Means, Output, Period};

use crate::grid::Grid;
use crate::ocean::Water;
use crate::{STEPS_PER_MONTH, Setup};

const WATER_DENSITY: f64 = 1025.0;
const WATER_HEAT: f64 = 3990.0;
/// The open water within this range of the coldest open water of its
/// hemisphere sinks, in K.
const SINK_RANGE_K: f64 = 2.0;
/// The water of the continental shelf does not sink, in m.
const SHELF_M: f64 = 200.0;
/// A cell with at least this ice cover in a month is not open water.
const ICE_COVER: f64 = 0.15;
const TOLERANCE: f64 = 1e-10;
const MAX_ITERATIONS: usize = 5000;
const NONE: u32 = u32::MAX;

/// The overturning circulation of a run.
pub struct Overturning {
    /// `L / d` of each edge, on the unit sphere.
    weight: Vec<[f64; 4]>,
    /// The connected sea of each cell. `NONE` on land.
    component: Vec<u32>,
    /// The potential of the flow of the mixed layer, in m³/s. The water
    /// flows from a high potential to a low one.
    chi: Vec<f64>,
    /// The sea cells, from the highest potential to the lowest.
    order: Vec<u32>,
    /// The water that rises and that sinks in each cell, in m³/s.
    rise: Vec<f64>,
    sink: Vec<f64>,
    /// The temperature of the deep water of each connected sea, in K.
    deep_k: Vec<f64>,
    b: Vec<f64>,
    r: Vec<f64>,
    z: Vec<f64>,
    p: Vec<f64>,
    ap: Vec<f64>,
    diag: Vec<f64>,
    iterations: usize,
}

impl Overturning {
    pub fn new(grid: &Grid, setup: &Setup) -> Overturning {
        let n = grid.len();
        let weight: Vec<[f64; 4]> = (0..n)
            .map(|i| grid.edges(i).map(|e| e.length / e.distance))
            .collect();
        let mut component = vec![NONE; n];
        let mut count = 0u32;
        let mut stack = Vec::new();
        for start in 0..n {
            if setup.land[start] || component[start] != NONE {
                continue;
            }
            component[start] = count;
            stack.push(start);
            while let Some(i) = stack.pop() {
                for e in grid.edges(i) {
                    let j = e.neighbor as usize;
                    if !setup.land[j] && component[j] == NONE {
                        component[j] = count;
                        stack.push(j);
                    }
                }
            }
            count += 1;
        }
        let mut diag = vec![0.0; n];
        for i in 0..n {
            if setup.land[i] {
                continue;
            }
            for (e, w) in grid.edges(i).iter().zip(weight[i]) {
                if !setup.land[e.neighbor as usize] {
                    diag[i] += w;
                }
            }
        }
        let zeros = || vec![0.0; n];
        Overturning {
            weight,
            component,
            chi: zeros(),
            order: Vec::new(),
            rise: zeros(),
            sink: zeros(),
            deep_k: vec![setup.params.freezing_k; count as usize],
            b: zeros(),
            r: zeros(),
            z: zeros(),
            p: zeros(),
            ap: zeros(),
            diag,
            iterations: 0,
        }
    }

    /// The potential of the flow of the mixed layer, in m³/s.
    pub fn potential(&self) -> &[f64] {
        &self.chi
    }

    /// The water that sinks in each cell, in m³/s.
    pub fn sinking(&self) -> &[f64] {
        &self.sink
    }

    pub fn iterations(&self) -> usize {
        self.iterations
    }

    /// Sets the sinking and the flow from the monthly means of the sea
    /// surface temperature and the ice cover in `means`: the closed months
    /// and the month that ends, if its sums are whole.
    pub fn update(&mut self, grid: &Grid, setup: &Setup, means: &Means) {
        let sst_at = means
            .outputs()
            .iter()
            .position(|&o| o == Output::SeaSurfaceTemperature);
        let ice_at = means.outputs().iter().position(|&o| o == Output::IceCover);
        let (Some(sst_at), Some(ice_at)) = (sst_at, ice_at) else {
            return;
        };
        let partial = means.partial();
        let mut months: Vec<(Vec<f64>, Vec<f64>)> = Vec::new();
        let whole = partial.count == STEPS_PER_MONTH;
        if whole {
            let k = f64::from(partial.count);
            let mean = |s: &[f64]| s.iter().map(|v| f64::from((v / k) as f32)).collect();
            months.push((mean(&partial.sums[sst_at]), mean(&partial.sums[ice_at])));
        }
        for m in 0..12 {
            if whole && m == partial.month {
                continue;
            }
            let sst = means
                .field(Output::SeaSurfaceTemperature)
                .get(Period::Month(m));
            let ice = means.field(Output::IceCover).get(Period::Month(m));
            if let (Some(sst), Some(ice)) = (sst, ice) {
                let f = |v: &[f32]| v.iter().map(|&x| f64::from(x)).collect();
                months.push((f(sst), f(ice)));
            }
        }
        self.update_from_months(grid, setup, &months);
    }

    /// Sets the sinking and the flow from the sea surface temperature, in
    /// °C, and the ice cover of some months.
    pub fn update_from_months(
        &mut self,
        grid: &Grid,
        setup: &Setup,
        months: &[(Vec<f64>, Vec<f64>)],
    ) {
        let n = grid.len();
        // The sinking of each cell: its share of the coldest open water of
        // its hemisphere, summed over the months.
        let mut share = vec![0.0; n];
        for (sst, ice) in months {
            for north in [true, false] {
                let open = |i: usize| {
                    !setup.land[i]
                        && setup.sea_depth_m[i] > SHELF_M
                        && ice[i] < ICE_COVER
                        && (grid.center(i)[2] >= 0.0) == north
                };
                let coldest = (0..n)
                    .filter(|&i| open(i))
                    .map(|i| sst[i])
                    .fold(f64::INFINITY, f64::min);
                for i in (0..n).filter(|&i| open(i)) {
                    share[i] += (1.0 - (sst[i] - coldest) / SINK_RANGE_K).max(0.0);
                }
            }
        }
        let flow = setup.params.overturning_m3_s;
        let mut total = [0.0; 2];
        for i in 0..n {
            let h = usize::from(grid.center(i)[2] < 0.0);
            total[h] += share[i] * grid.area(i);
        }
        let components = self.deep_k.len();
        let mut sunk = vec![0.0; components];
        let mut area = vec![0.0; components];
        for i in 0..n {
            self.sink[i] = 0.0;
            self.rise[i] = 0.0;
            let c = self.component[i];
            if c == NONE {
                continue;
            }
            let h = usize::from(grid.center(i)[2] < 0.0);
            if total[h] > 0.0 {
                self.sink[i] = flow * share[i] * grid.area(i) / total[h];
            }
            sunk[c as usize] += self.sink[i];
            area[c as usize] += grid.area(i);
        }
        // The deep water rises evenly through its connected sea.
        for i in 0..n {
            let c = self.component[i];
            if c != NONE {
                self.rise[i] = sunk[c as usize] * grid.area(i) / area[c as usize];
                self.b[i] = self.rise[i] - self.sink[i];
            } else {
                self.b[i] = 0.0;
            }
        }
        self.iterations = self.solve(grid);
        self.order = (0..n as u32)
            .filter(|&i| self.component[i as usize] != NONE)
            .collect();
        let chi = &self.chi;
        self.order
            .sort_by(|&a, &b| chi[b as usize].total_cmp(&chi[a as usize]));
    }

    /// Solves `Σ w (χ_i − χ_j) = b_i` on the sea cells with conjugate
    /// gradients and a Jacobi preconditioner, from 0. The right side sums to
    /// 0 on each connected sea, so the system has a solution.
    fn solve(&mut self, grid: &Grid) -> usize {
        let n = grid.len();
        let sea = |i: usize| self.component[i] != NONE;
        let apply = |x: &[f64], out: &mut [f64]| {
            for i in 0..n {
                out[i] = 0.0;
                if !sea(i) {
                    continue;
                }
                let mut v = self.diag[i] * x[i];
                for (e, w) in grid.edges(i).iter().zip(self.weight[i]) {
                    let j = e.neighbor as usize;
                    if sea(j) {
                        v -= w * x[j];
                    }
                }
                out[i] = v;
            }
        };
        let mut x = vec![0.0; n];
        let mut ap = std::mem::take(&mut self.ap);
        let (mut rz, mut norm) = (0.0, 0.0);
        for i in 0..n {
            let open = sea(i) && self.diag[i] > 0.0;
            self.r[i] = if open { self.b[i] } else { 0.0 };
            self.z[i] = if open { self.r[i] / self.diag[i] } else { 0.0 };
            self.p[i] = self.z[i];
            rz += self.r[i] * self.z[i];
            norm += self.b[i] * self.b[i];
        }
        let limit = TOLERANCE * TOLERANCE * norm;
        let mut iterations = 0;
        while iterations < MAX_ITERATIONS && norm > 0.0 {
            let rr: f64 = self.r.iter().map(|r| r * r).sum();
            if rr <= limit {
                break;
            }
            apply(&self.p, &mut ap);
            let pap: f64 = self.p.iter().zip(&ap).map(|(p, a)| p * a).sum();
            if pap <= 0.0 {
                break;
            }
            let alpha = rz / pap;
            let mut next = 0.0;
            for i in 0..n {
                if !sea(i) || self.diag[i] == 0.0 {
                    continue;
                }
                x[i] += alpha * self.p[i];
                self.r[i] -= alpha * ap[i];
                self.z[i] = self.r[i] / self.diag[i];
                next += self.r[i] * self.z[i];
            }
            let beta = next / rz;
            rz = next;
            for i in 0..n {
                self.p[i] = self.z[i] + beta * self.p[i];
            }
            iterations += 1;
        }
        self.ap = ap;
        self.chi = x;
        iterations
    }

    /// Carries the temperature `t` of the open water with the overturning
    /// for one step of `dt` seconds, by an implicit upwind step. The flow
    /// has a potential, so a sweep from the highest potential to the lowest
    /// solves the step exactly. Adds the heat that flows into each frozen
    /// cell to `heat`, in W/m².
    pub fn advect(
        &mut self,
        grid: &Grid,
        setup: &Setup,
        water: &[Water],
        dt: f64,
        t: &mut [f64],
        heat: &mut [f64],
    ) {
        let freezing = setup.params.freezing_k;
        let a2 = setup.radius_m * setup.radius_m;
        // The open water shares its temperature with the air above it.
        let depth =
            (setup.air_capacity + setup.params.ocean_capacity) / (WATER_DENSITY * WATER_HEAT);
        let components = self.deep_k.len();
        let mut sums = vec![[0.0; 2]; components];
        for &i in &self.order {
            let i = i as usize;
            let c = self.component[i] as usize;
            let mut inflow = self.rise[i];
            let mut carried = self.rise[i] * self.deep_k[c];
            for (e, w) in grid.edges(i).iter().zip(self.weight[i]) {
                let j = e.neighbor as usize;
                if self.component[j] == NONE || self.chi[j] <= self.chi[i] {
                    continue;
                }
                let f = w * (self.chi[j] - self.chi[i]);
                let value = if water[j] == Water::Frozen {
                    freezing
                } else {
                    t[j]
                };
                inflow += f;
                carried += f * value;
            }
            if water[i] == Water::Open {
                let volume = grid.area(i) * a2 * depth / dt;
                t[i] = (volume * t[i] + carried) / (volume + inflow);
                sums[c][0] += self.sink[i] * t[i];
            } else {
                heat[i] += WATER_DENSITY * WATER_HEAT * (carried - inflow * freezing)
                    / (grid.area(i) * a2);
                sums[c][0] += self.sink[i] * freezing;
            }
            sums[c][1] += self.sink[i];
        }
        // The water that sinks fills the deep water that rises.
        for (deep, [heat, flow]) in self.deep_k.iter_mut().zip(sums) {
            if flow > 0.0 {
                *deep = heat / flow;
            }
        }
    }

    pub fn heap_bytes(&self) -> u64 {
        let f64s = [
            &self.chi,
            &self.rise,
            &self.sink,
            &self.b,
            &self.r,
            &self.z,
            &self.p,
            &self.ap,
            &self.diag,
            &self.deep_k,
        ]
        .iter()
        .map(|v| v.capacity())
        .sum::<usize>();
        (f64s * 8
            + self.weight.capacity() * 32
            + self.component.capacity() * 4
            + self.order.capacity() * 4) as u64
    }
}
