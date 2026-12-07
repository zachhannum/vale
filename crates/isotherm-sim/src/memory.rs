//! The memory of a run at each grid size, for the memory budget of each
//! device.

use std::sync::Arc;

use isotherm_fields::{Field, KEEP_YEARS, Output, cells};

use crate::air::Air;
use crate::grid::Grid;
use crate::preview::RAIN_BANDS;
use crate::solver::Solver;
use crate::{advection, circulation, ice_drift, model, ocean};

/// The bytes of the fields of one finished year with all outputs at face
/// size `n`, with the counts of its shared pointer and its list.
fn year_bytes(n: usize) -> u64 {
    let k = Output::ALL.len();
    (k * cells(n) * 13 * 4 + k * size_of::<Field>() + 16 + size_of::<Vec<Field>>()) as u64
}

/// The bytes of the finished years that a run keeps in its means, which a
/// new model does not hold yet.
pub fn history_bytes(n: usize) -> u64 {
    KEEP_YEARS as u64 * year_bytes(n)
}

/// The bytes of [`isotherm_fields::Means`] with all outputs at face size
/// `n`, with all of its finished years.
fn means_bytes(n: usize) -> u64 {
    let cells = cells(n);
    let k = Output::ALL.len();
    (k * cells * (13 * 4 + 8)
        + k * size_of::<Field>()
        + k * size_of::<Vec<f64>>()
        + k * size_of::<Output>()
        + KEEP_YEARS * size_of::<Arc<Vec<Field>>>()) as u64
        + KEEP_YEARS as u64 * year_bytes(n)
}

/// The heap bytes of the terrain of a [`crate::Setup`] at face size `n`:
/// the land, the mean height, the depth of the sea, the height and relief
/// of each band, the mass of the air above the mean height, and the slope.
pub fn setup_bytes(face_size: usize) -> u64 {
    let bands = 2 * size_of::<[f64; model::SNOW_BANDS]>() as u64;
    cells(face_size) as u64 * (8 + 8 + bands + 1 + 8 + 8 + 24)
}

/// The heap bytes of a [`crate::Ledger`] at face size `n`, with all of its
/// finished years and without the log of the years.
pub fn ledger_bytes(face_size: usize) -> u64 {
    means_bytes(face_size)
}

/// The heap bytes of a model at face size `n`: the grid tables, the cell
/// data, the state, the solver, the air, and the means of all outputs.
pub fn model_bytes(face_size: usize) -> u64 {
    let cells = cells(face_size) as u64;
    let ocean =
        ((ocean::F64_PER_CELL + circulation::F64_PER_CELL + ice_drift::F64_PER_CELL) * 8) as u64;
    // The land, the water, the ice before the drift, the rain band, and the
    // kind of the cloud of each cell take a byte each.
    let own = (model::F64_PER_CELL * 8 + 5) as u64;
    // The weights between the rain bands, and the temperature and the two
    // sums of the anvils of each band.
    let rain = ((RAIN_BANDS * RAIN_BANDS + 3 * RAIN_BANDS) * 8) as u64;
    // The transport of heat: its buffers, its corners, and its bands.
    let heat = (advection::F64_PER_CELL * 8) as u64 + advection::Corners::BYTES_PER_CELL + 6;
    cells * (Grid::bytes_per_cell() + ocean + crate::overturning::BYTES_PER_CELL + own + heat)
        + Solver::bytes(face_size)
        + Air::bytes(face_size)
        + crate::gyre::bytes(face_size)
        + crate::gyre::factor_bytes(face_size)
        + means_bytes(face_size)
        + rain
}

/// The heap bytes of one [`crate::RunState`] at face size `n`, beside the
/// model that it copies. The copy shares the finished years of the means,
/// and the model replaces at most one of them while the app saves the
/// copy.
pub fn snapshot_bytes(face_size: usize) -> u64 {
    cells(face_size) as u64 * (10 + model::SNOW_BANDS as u64) * 8
        + cells(crate::gyre::face_size(face_size)) as u64 * 8
        + (Air::state_len(face_size)
            + crate::preview::carry_len(face_size)
            + crate::preview::salt_len(face_size)
            + 1) as u64
            * 8
        + means_bytes(face_size)
        - (KEEP_YEARS as u64 - 1) * year_bytes(face_size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Model;
    use isotherm_world::{Planet, World};

    /// A world of sea, which the model keeps stable for years.
    fn ocean() -> World {
        let mut world = World::flat("Ocean", Planet::earth(), 16);
        world.terrain.sea_level_m = 100.0;
        world
    }

    /// The bytes of a model and of a copy of its state at each face size.
    const TABLE: [(usize, u64, u64); 4] = [
        (32, 64_946_295, 11_515_695),
        (64, 342_767_351, 46_315_311),
        (128, 756_603_895, 182_564_655),
        (256, 2_412_684_791, 727_562_031),
    ];

    /// True if `got` is within 0.05 % of `estimate`. A buffer of one f64
    /// for each cell that the estimate leaves out is about 0.08 % of a
    /// model.
    fn close(got: u64, estimate: u64) -> bool {
        (0.9995..=1.0005).contains(&(got as f64 / estimate as f64))
    }

    #[test]
    fn the_bytes_are_close_to_a_built_model() {
        let world = ocean();
        for n in [16, 32] {
            let mut model = Model::new(&world, n);
            model.run(31);
            // The run has no finished year yet, and a copy of the means
            // has no room for them.
            let history = KEEP_YEARS as u64 * year_bytes(n);
            // A world of sea has no factors of the gyres.
            let factors = crate::gyre::factor_bytes(n);
            let got = model.heap_bytes() + history + factors;
            assert!(close(got, model_bytes(n)), "{n}: {got}");
            let room = (KEEP_YEARS * size_of::<Arc<Vec<Field>>>()) as u64;
            let snapshot = model.snapshot().heap_bytes() + year_bytes(n) + room;
            assert!(
                close(snapshot, snapshot_bytes(n)),
                "{n} snapshot: {snapshot}"
            );
        }
    }

    #[test]
    fn model_bytes_counts_the_finished_years() {
        let n = 8;
        let world = ocean();
        // A run with the means of all the years that it keeps, from a saved
        // run whose means hold made-up years.
        let mut state = Model::new(&world, n).snapshot();
        let zeros = vec![0.0; cells(n)];
        let values: Vec<&[f64]> = vec![&zeros; Output::ALL.len()];
        let mut means = isotherm_fields::Means::new(n, &Output::ALL);
        for _ in 0..=KEEP_YEARS {
            for month in 0..12 {
                for _ in 0..crate::STEPS_PER_MONTH {
                    means.add(month, &values);
                }
                means.close();
            }
        }
        state.means = means;
        state.step = u64::from(crate::STEPS_PER_YEAR) * (KEEP_YEARS as u64 + 1);
        let mut model = Model::restore(&world, state).unwrap();
        // One step makes the buffers that the first step allocates.
        model.run(1);
        assert_eq!(model.means().finished_years(), KEEP_YEARS);
        // The budget leaves out the small log of the years.
        let log = |years: usize| (years * size_of::<crate::YearSummary>()) as u64;
        let model_log = log(model.years_capacity());
        let factors = crate::gyre::factor_bytes(n);
        assert!(close(
            model.heap_bytes() - model_log + factors,
            model_bytes(n)
        ));
        assert_eq!(model.setup().heap_bytes(), setup_bytes(n));
        assert_eq!(model.ledger().heap_bytes() - model_log, ledger_bytes(n));
        let snapshot = model.snapshot();
        let snapshot_log = log(snapshot.years.capacity());
        let shared = snapshot.means.shared_bytes();
        assert_eq!(shared, KEEP_YEARS as u64 * year_bytes(n));
        let got = snapshot.heap_bytes() - snapshot_log - shared + year_bytes(n);
        assert!(close(got, snapshot_bytes(n)), "{got}");
    }

    #[test]
    fn the_bytes_of_each_grid_size_match_the_design_table() {
        for (n, model, snapshot) in TABLE {
            assert_eq!(
                (model_bytes(n), snapshot_bytes(n)),
                (model, snapshot),
                "{n}"
            );
        }
    }
}
