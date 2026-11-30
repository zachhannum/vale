//! The rivers of a world: the runoff of the model flows down the flow
//! network of `vale-terrain`, at the resolution of the terrain with at most
//! `FLOW_SIZE` cells on each face. The water of a basin of the depression
//! mask evaporates from its lake, so the rivers of a dry basin end there.

use isotherm_world::World;
use vale_terrain::{CoarseHeights, Elevation, FlowMap};

use crate::grid::{Grid, Vector};
use crate::model::{Params, saturation};
use crate::water::DAY_S;

/// The flow network of a world on the grid of a model.
pub struct Rivers {
    flow: FlowMap,
    /// The model cell of each flow cell.
    cell: Vec<u32>,
    /// The area of each flow cell, in m²: the area of its model cell over
    /// the flow cells in it.
    area_m2: Vec<f64>,
    /// True for each flow cell of the sea.
    sea: Vec<bool>,
}

/// A piece of a river from the center of a flow cell to the center of the
/// cell that takes its water.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RiverSegment {
    pub from: Vector,
    pub to: Vector,
    /// The water that flows through the piece, in m³/s.
    pub discharge: f32,
}

impl Rivers {
    /// The flow network of `world`, with the sea below its sea level, for
    /// the cells of `grid`.
    pub fn new(world: &World, grid: &Grid) -> Rivers {
        let terrain = &world.terrain;
        let m = CoarseHeights::size_for(terrain.heights.face_size());
        let elevation = Elevation::default();
        let heights = CoarseHeights::from_fn(m, |d| {
            let level = terrain.heights.sample(d);
            elevation.level(terrain.meters(level) - terrain.sea_level_m)
        });
        let flow = FlowMap::new(&heights);
        let count = flow.cell_count();
        let cell: Vec<u32> = (0..count)
            .map(|i| grid.cell_of(flow.cell_dir(i)) as u32)
            .collect();
        let mut per_cell = vec![0u32; grid.len()];
        for &c in &cell {
            per_cell[c as usize] += 1;
        }
        let r2 = world.planet.radius_m * world.planet.radius_m;
        let area_m2 = cell
            .iter()
            .map(|&c| grid.area(c as usize) * r2 / f64::from(per_cell[c as usize]))
            .collect();
        let sea = (0..count)
            .map(|i| {
                let (face, x, y) = (i / (m * m), i % m, i / m % m);
                flow.receiver(face, x, y).is_none()
            })
            .collect();
        Rivers {
            flow,
            cell,
            area_m2,
            sea,
        }
    }

    /// The water that flows through each flow cell, in m³/s, from the
    /// runoff of each model cell and the evaporation of open water of each
    /// model cell, both in mm/day. A cell of the depression mask loses the
    /// evaporation of its lake, so a basin that loses more than its inflow
    /// ends its rivers. A sea cell gets the water of the rivers that end in
    /// it.
    pub fn discharge(&self, runoff_mm_day: &[f32], lake_mm_day: &[f32]) -> Vec<f32> {
        let depressions = self.flow.depressions();
        let local: Vec<f64> = (0..self.cell.len())
            .map(|i| {
                let c = self.cell[i] as usize;
                let mut mm = f64::from(runoff_mm_day[c]);
                if depressions[i] {
                    mm -= f64::from(lake_mm_day[c]);
                }
                mm / 1000.0 / DAY_S * self.area_m2[i]
            })
            .collect();
        self.flow
            .accumulate(&local)
            .into_iter()
            .map(|q| q as f32)
            .collect()
    }

    /// The pieces of the rivers whose discharge is at least `min`, in m³/s.
    pub fn segments(&self, discharge: &[f32], min: f32) -> Vec<RiverSegment> {
        self.flow
            .flow_segments()
            .filter(|&(i, _, _)| discharge[i] >= min)
            .map(|(i, from, to)| RiverSegment {
                from,
                to,
                discharge: discharge[i],
            })
            .collect()
    }

    /// The water that the rivers give to the sea, in m³/s.
    pub fn to_sea(&self, discharge: &[f32]) -> f64 {
        (0..self.sea.len())
            .filter(|&i| self.sea[i])
            .map(|i| f64::from(discharge[i]))
            .sum()
    }

    /// The flow network.
    pub fn flow(&self) -> &FlowMap {
        &self.flow
    }

    /// The model cell of each flow cell.
    pub fn cells(&self) -> &[u32] {
        &self.cell
    }

    /// True for each flow cell of the sea.
    pub fn sea(&self) -> &[bool] {
        &self.sea
    }

    /// The area of each flow cell, in m².
    pub fn areas_m2(&self) -> &[f64] {
        &self.area_m2
    }
}

/// The evaporation of open water, in mm/day, from the monthly means of a
/// cell: the temperature `t_c`, in °C, the humidity `q_g_kg`, in g/kg, and
/// the wind speed, in m/s. It uses the bulk formula of the sea, with the
/// factor of the humidity setting `factor`, at the surface pressure
/// `pressure_pa`.
pub fn lake_evaporation_mm_day(
    p: &Params,
    pressure_pa: f64,
    t_c: f64,
    q_g_kg: f64,
    wind: f64,
    factor: f64,
) -> f64 {
    let density = pressure_pa / (p.gas_constant * p.standard_temperature_k);
    let speed = (wind * wind + p.gust_m_s * p.gust_m_s).sqrt();
    let qs = saturation(t_c + 273.15, pressure_pa).0;
    let rate = density * p.exchange * factor * speed * (qs - q_g_kg / 1000.0);
    rate.max(0.0) * DAY_S
}
