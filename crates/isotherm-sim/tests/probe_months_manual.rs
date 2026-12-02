//! Runs the Earth preset for 12 months and prints, for each month, the
//! largest wind and the range of the temperature of the top 4 levels.

use isotherm_sim::observations::OBSERVATION_FACE_SIZE;
use isotherm_sim::{Model, STEPS_PER_MONTH};

#[test]
#[ignore = "manual"]
fn manual_months() {
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::new(&world, OBSERVATION_FACE_SIZE);
    for month in 1..=12 {
        model.run(u64::from(STEPS_PER_MONTH));
        let atm = model.atmosphere();
        let cells = atm.core_grid().len();
        let l = atm.levels();
        let st = atm.state();
        let t0 = cells + 2 * cells * l;
        let top = &st[t0..t0 + 4 * cells];
        let min = top.iter().copied().fold(f64::MAX, f64::min);
        let max = top.iter().copied().fold(f64::MIN, f64::max);
        eprintln!(
            "PROBE month {month}: max wind {:.1} m/s, top4 T {min:.1}..{max:.1} K, end {:?}",
            atm.diagnostics().max_wind,
            model.end()
        );
        if model.end().is_some() {
            break;
        }
    }
}
