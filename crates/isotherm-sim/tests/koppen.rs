//! The reference classes against the map of Beck et al. (2023).

use isotherm_classify::agreement;
use isotherm_sim::Grid;
use isotherm_sim::observations::{ANTARCTICA_DEG, Kind, Reference};

/// The agreement of the reference classes with the map of Beck et al.
/// resampled by majority, on the grid of 64, for the main classes and for
/// the 30 classes.
const MAIN_64: f64 = 0.9549;
const FULL_64: f64 = 0.9064;

#[test]
#[ignore = "needs earth-64.bin"]
fn the_reference_classes_agree_with_the_map_of_beck_et_al() {
    let reference = Reference::earth(64).unwrap();
    let grid = Grid::new(64);
    let counted = |i: usize| {
        reference.kind[i] == Kind::Land && grid.lat_lon(i).0.to_degrees() > ANTARCTICA_DEG
    };
    let classes: Vec<_> = reference
        .classes()
        .into_iter()
        .enumerate()
        .map(|(i, c)| c.filter(|_| counted(i)))
        .collect();
    let a = agreement(&classes, &reference.beck_majority, grid.areas());
    eprintln!(
        "main {:.4}, full {:.4}, over {:.3} sr\n{}",
        a.main,
        a.full,
        a.weight,
        isotherm_classify::confusion_lines(&a, 0.05).join("\n")
    );
    assert!((a.main - MAIN_64).abs() <= 0.005, "{}", a.main);
    assert!((a.full - FULL_64).abs() <= 0.005, "{}", a.full);
}
