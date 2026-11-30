//! The score of the Köppen-Geiger classes of a run.

use isotherm_classify::{Agreement, Class, agreement, classify_daily, confusion_lines};
use isotherm_fields::Output;

use super::reference::{Kind, Reference};
use super::{ANTARCTICA_DEG, Check, Goal, RunMeans};

/// The smallest share of a reference class that the confusion table shows.
const CONFUSION_SHARE: f64 = 0.05;

/// The most lines of the confusion table.
const CONFUSION_LINES: usize = 25;

/// The phase from which the CI job holds the score to its target.
const PHASE: u8 = 3;

/// The classes of a run and their agreement with the observations.
#[derive(Clone, Debug, PartialEq)]
pub struct KoppenScore {
    /// The class of each cell that the score counts.
    pub classes: Vec<Option<Class>>,
    /// The agreement with the reference classes.
    pub reference: Agreement,
    /// The agreement with the map of Beck et al. resampled by majority.
    pub map: Agreement,
    /// The checks `koppen_main`, `koppen_full`, `koppen_map_main`, and
    /// `koppen_map_full`, in %.
    pub checks: Vec<Check>,
}

/// The score of the classes of a run on the cells that are land in the
/// run and in the observations, without Antarctica, weighted by area.
pub fn koppen(run: &RunMeans, reference: &Reference) -> Result<KoppenScore, String> {
    let grid = run.grid;
    if grid.n() != reference.face_size {
        return Err(format!(
            "the observations are on a grid of {}, and the run is on a grid of {}",
            reference.face_size,
            grid.n()
        ));
    }
    let t = run.months(Output::Temperature)?;
    let p = run.months(Output::Precipitation)?;
    let classes: Vec<Option<Class>> = (0..grid.len())
        .map(|i| {
            let counted = run.land[i]
                && reference.kind[i] == Kind::Land
                && grid.lat_lon(i).0.to_degrees() > ANTARCTICA_DEG;
            counted.then(|| {
                classify_daily(
                    &std::array::from_fn(|m| t[m][i]),
                    &std::array::from_fn(|m| p[m][i]),
                )
            })
        })
        .collect();
    let weights = grid.areas();
    let reference_agreement = agreement(&classes, &reference.classes(), weights);
    let map = agreement(&classes, &reference.beck_majority, weights);
    let check =
        |key, name, goal, value: f64| Check::new(key, name, "%", goal, PHASE, Ok(100.0 * value));
    let higher = Goal::NoWorse {
        higher_better: true,
    };
    let checks = vec![
        check(
            "koppen_main",
            "Köppen agreement with the reference classes, main classes",
            Goal::AtLeast(70.0),
            reference_agreement.main,
        ),
        check(
            "koppen_full",
            "Köppen agreement with the reference classes, 30 classes",
            higher,
            reference_agreement.full,
        ),
        check(
            "koppen_map_main",
            "Köppen agreement with the map of Beck et al., main classes",
            higher,
            map.main,
        ),
        check(
            "koppen_map_full",
            "Köppen agreement with the map of Beck et al., 30 classes",
            higher,
            map.full,
        ),
    ];
    Ok(KoppenScore {
        classes,
        reference: reference_agreement,
        map,
        checks,
    })
}

/// The score as text: the shares in % and the confusion table.
pub fn koppen_report(score: &KoppenScore) -> String {
    let mut lines = vec![
        format!(
            "Agreement with the reference classes: {:.1} % of the main classes, {:.1} % of the 30 classes",
            100.0 * score.reference.main,
            100.0 * score.reference.full
        ),
        format!(
            "Agreement with the map of Beck et al.: {:.1} % of the main classes, {:.1} % of the 30 classes",
            100.0 * score.map.main,
            100.0 * score.map.full
        ),
        "Confusion with the reference classes:".to_owned(),
    ];
    lines.extend(
        confusion_lines(&score.reference, CONFUSION_SHARE)
            .into_iter()
            .take(CONFUSION_LINES)
            .map(|l| format!("  {l}")),
    );
    lines.join("\n")
}
