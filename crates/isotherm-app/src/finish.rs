//! The finishing step of a run: the temperature, the rain, and the snow of
//! each month on the finishing grid of the quality setting.

use isotherm_fields::{Field, Means, Output};
use isotherm_finish::{Constants, FinishedMonth, Finisher, MonthInputs};
use isotherm_sim::{Fine, Grid, Params};
use isotherm_world::World;

use crate::run::Maps;

/// The outputs that the finishing step gives.
pub const FINISHED: [Output; 3] = [Output::Temperature, Output::Precipitation, Output::Snowfall];

/// The outputs that the finishing step reads.
const INPUTS: [Output; 4] = [
    Output::Temperature,
    Output::Precipitation,
    Output::WindEast,
    Output::WindNorth,
];

/// The tables of the finishing step of one world.
pub struct Finishing {
    finisher: Finisher,
    fine: Fine,
    grid: usize,
}

impl Finishing {
    /// The finishing step of `world` for a run at face size `grid` and the
    /// quality `quality`.
    pub fn new(world: &World, grid: usize, quality: usize) -> Finishing {
        let terrain = world.terrain.heights.face_size();
        let size = Finisher::size_for(quality, terrain, grid);
        let cells = Grid::new(grid);
        let constants = Constants::new(world, &Params::earth());
        Finishing {
            fine: Fine::new(world, &cells, constants.lapse),
            finisher: Finisher::new(world, &cells, size, constants),
            grid,
        }
    }

    /// The face size of the finishing grid.
    pub fn size(&self) -> usize {
        self.finisher.size()
    }

    /// The face size of the run that it finishes.
    pub fn grid(&self) -> usize {
        self.grid
    }

    /// The finished values of month `m` of `fields`, the fields of
    /// `outputs`, if they hold the month at the face size of the run.
    fn month(&self, outputs: &[Output], fields: &[Field], m: usize) -> Option<FinishedMonth> {
        let get = |o: Output| {
            let i = outputs.iter().position(|&x| x == o)?;
            let field = fields.get(i)?;
            (field.face_size == self.grid && field.filled[m]).then_some(&field.months[m][..])
        };
        let [t, p, ue, vn] = INPUTS.map(get);
        let inputs = MonthInputs {
            temperature: t?,
            precipitation: p?,
            wind_east: ue?,
            wind_north: vn?,
            humidity: get(Output::Humidity),
        };
        Some(self.finisher.finish(&self.fine, &inputs))
    }

    /// Finishes month `m` of `means` into `year`, the finished maps of the
    /// year.
    pub fn month_of(&self, means: &Means, m: usize, year: &mut Maps) {
        if let Some(month) = self.month(means.outputs(), means.fields(), m) {
            put(year, m, month);
        }
    }

    /// The finished maps of the twelve months of `maps`, or `None` if
    /// `maps` lacks a month or is not on the grid of the run.
    pub fn maps(&self, maps: &Maps) -> Option<Maps> {
        let mut year = self.empty();
        for m in 0..12 {
            put(&mut year, m, self.month(&maps.outputs, &maps.fields, m)?);
        }
        Some(year)
    }

    /// The finished maps with no month filled.
    pub fn empty(&self) -> Maps {
        Maps {
            outputs: FINISHED.to_vec(),
            fields: FINISHED.map(|_| Field::new(self.size())).to_vec(),
            finished: None,
        }
    }
}

/// Puts the finished values of month `m` into `year`.
fn put(year: &mut Maps, m: usize, month: FinishedMonth) {
    let values = [month.temperature, month.precipitation, month.snowfall];
    for (field, v) in year.fields.iter_mut().zip(values) {
        field.months[m] = v;
        field.filled[m] = true;
        if field.filled.iter().all(|&f| f) {
            field.update_year();
        }
    }
}

/// The bytes of the finishing step at the finishing grid of face size
/// `size` for a run at face size `grid`: the tables of the step and of the
/// terrain for the run, the work of a month, and three copies of the
/// finished maps: the year of the worker, its copy in the report of the
/// year, and the old maps of the app. The app also keeps the tables of the
/// fine values of the finishing grid, and it builds them from a grid of
/// that size.
pub fn finish_bytes(size: usize, grid: usize) -> u64 {
    if size <= grid {
        return 0;
    }
    let maps = isotherm_fields::cells(size) as u64 * 13 * 4 * FINISHED.len() as u64;
    Finisher::table_bytes(size, grid)
        + Finisher::work_bytes(size)
        + Fine::grid_bytes(grid)
        + 3 * maps
        + Fine::grid_bytes(size)
        + Grid::bytes_per_cell() * isotherm_fields::cells(size) as u64
}
