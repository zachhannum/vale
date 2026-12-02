//! Finds the first bad value of the Earth preset run. Run with `ISO_PROBE=1`.

use isotherm_sim::observations::OBSERVATION_FACE_SIZE;
use isotherm_sim::{Model, STEPS_PER_MONTH};

#[test]
#[ignore = "manual"]
fn manual_first_bad_value() {
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::new(&world, OBSERVATION_FACE_SIZE);
    model.run(5 * u64::from(STEPS_PER_MONTH));
    eprintln!(
        "month 5 reached, end {:?}, step {}",
        model.end(),
        model.step_count()
    );
    model.run(3 * u64::from(STEPS_PER_MONTH));
    eprintln!("end {:?}, step {}", model.end(), model.step_count());
}
