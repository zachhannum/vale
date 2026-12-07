//! Finds the first model step with a non-finite value in the state of the air.

use isotherm_sim::observations::OBSERVATION_FACE_SIZE;
use isotherm_sim::{Model, STEPS_PER_MONTH};

#[test]
#[ignore = "manual"]
fn manual_first_bad() {
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::new(&world, OBSERVATION_FACE_SIZE);
    for step in 0..u64::from(STEPS_PER_MONTH) {
        model.run(1);
        let atm = model.atmosphere();
        let cells = atm.core_grid().len();
        let l = atm.levels();
        let st = atm.state();
        if let Some(i) = st.iter().position(|v| !v.is_finite()) {
            let region = if i < cells {
                "ps".to_string()
            } else if i < cells + 2 * cells * l {
                format!("wind, level {}", (i - cells) % (cells * l) / cells)
            } else if i < cells + 3 * cells * l {
                format!("T, level {}", (i - cells - 2 * cells * l) / cells)
            } else {
                format!("index {i} of {}", st.len())
            };
            eprintln!(
                "PROBE step {step}: first bad {region}, max wind {:.1}, end {:?}",
                atm.diagnostics().max_wind,
                model.end()
            );
            return;
        }
        if step % 50 == 0 {
            eprintln!("PROBE step {step}: wind {:.1}", atm.diagnostics().max_wind);
        }
        if model.end().is_some() {
            eprintln!("PROBE step {step}: end {:?}", model.end());
            return;
        }
    }
}
