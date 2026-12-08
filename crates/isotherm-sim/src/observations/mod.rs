//! The checks of the Earth preset against observations, and the score of
//! its Köppen-Geiger classes.
//!
//! `scripts/isotherm-data/observations.py` averages the observations onto
//! the cells of each grid of the quality setting and writes one reference
//! file for each grid. `docs/isotherm/DESIGN.md` lists the checks under
//! "Correctness", and `docs/isotherm/SCIENCE.md` gives the data sets.

use std::path::PathBuf;

use isotherm_fields::{Field, Output, Period};

use crate::{Fine, Grid};

mod checks;
mod diagnose;
mod finished;
mod koppen;
mod reference;
pub mod stats;

pub use checks::{
    BASINS, CERES, LatLonBox, PAIRS, Pair, REGIONS, SOIL_FIELD_CAPACITY, checks, radiation_checks,
};
pub use diagnose::{
    DIAGNOSIS_REGIONS, OutputDiagnosis, Region, RegionStats, SPEED_BANDS, SPEED_CLASSES, SpeedRow,
    WORST_CELLS, WorstCell, diagnose, diagnose_report, speeds, speeds_report, speeds_tsv,
    write_cells, write_grid,
};
pub use finished::Finished;
pub use koppen::{KoppenScore, koppen, koppen_report};
pub use reference::{
    CellReference, Kind, MAGIC, PointReference, Reference, ReferenceField, parse_points,
    reference_dir,
};

/// The face size of the grid of the test of the checks.
pub const OBSERVATION_FACE_SIZE: usize = 32;

/// The phase of the work.
pub const PHASE: u8 = 2;

/// The southern limit of the land checks, in degrees, so that Antarctica
/// is not in them.
pub const ANTARCTICA_DEG: f64 = -60.0;

/// The variable that makes a run write its values to the file of the last
/// values of its grid.
pub const UPDATE_LAST: &str = "ISOTHERM_UPDATE_LAST";

/// The monthly means of a run, on the grid of the reference.
pub struct RunMeans<'a> {
    pub grid: &'a Grid,
    /// True for each cell that is land in the model.
    pub land: &'a [bool],
    /// The mean height of the land of each cell in the model, in m.
    pub height_m: &'a [f64],
    /// The output fields of the run.
    pub fields: Vec<(Output, &'a Field)>,
    /// The radius of the planet, in m.
    pub radius_m: f64,
    /// The tables of the values at the resolution of the terrain, for the
    /// check of the land points.
    pub fine: Option<&'a Fine>,
    /// The values of the finishing step, for the checks of the land points.
    pub finished: Option<Finished<'a>>,
}

impl RunMeans<'_> {
    /// The field of an output, if the run has it.
    pub fn field(&self, output: Output) -> Option<&Field> {
        self.fields
            .iter()
            .find(|(o, _)| *o == output)
            .map(|(_, f)| *f)
    }

    /// The twelve months of an output, or a note of why there are none.
    pub fn months(&self, output: Output) -> Result<[&[f32]; 12], String> {
        let field = self
            .field(output)
            .ok_or_else(|| format!("the run has no {}", output.key()))?;
        let months: Vec<&[f32]> = (0..12)
            .map(|m| field.get(Period::Month(m)))
            .collect::<Option<_>>()
            .ok_or("the run has no full year")?;
        Ok(months.try_into().unwrap())
    }

    /// The yearly mean of an output, or a note of why there is none.
    pub fn year(&self, output: Output) -> Result<&[f32], String> {
        self.field(output)
            .ok_or_else(|| format!("the run has no {}", output.key()))?
            .get(Period::Year)
            .ok_or_else(|| "the run has no full year".to_owned())
    }
}

/// What a check must reach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    /// The largest value that passes.
    AtMost(f64),
    /// The smallest value that passes.
    AtLeast(f64),
    /// No target: the value only must not get worse.
    NoWorse { higher_better: bool },
}

impl Goal {
    pub fn higher_better(self) -> bool {
        match self {
            Goal::AtMost(_) => false,
            Goal::AtLeast(_) => true,
            Goal::NoWorse { higher_better } => higher_better,
        }
    }

    /// True if `value` reaches the target. A goal with no target always
    /// passes.
    pub fn passes(self, value: f64) -> bool {
        match self {
            Goal::AtMost(t) => value <= t,
            Goal::AtLeast(t) => value >= t,
            Goal::NoWorse { .. } => true,
        }
    }

    /// True if `value` is worse than `last` by more than the tolerance.
    pub fn worse(self, value: f64, last: f64) -> bool {
        let tolerance = LAST_TOLERANCE.max(LAST_RELATIVE * last.abs());
        if self.higher_better() {
            value < last - tolerance
        } else {
            value > last + tolerance
        }
    }
}

/// One check against observations.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// The key of the check in the file of the last values.
    pub key: &'static str,
    pub name: &'static str,
    /// `None` for a check that the run or the reference cannot give.
    pub value: Option<f64>,
    pub unit: &'static str,
    pub goal: Goal,
    /// The phase from which the CI job holds the check to its target.
    pub phase: u8,
    /// Why the check has no value, or more lines for the report.
    pub note: String,
}

impl Check {
    /// A check from its result. An error leaves it with no value.
    pub fn new(
        key: &'static str,
        name: &'static str,
        unit: &'static str,
        goal: Goal,
        phase: u8,
        value: Result<f64, String>,
    ) -> Check {
        let (value, note) = match value {
            Ok(v) if v.is_finite() => (Some(v), String::new()),
            Ok(_) => (None, "no value".to_owned()),
            Err(note) => (None, note),
        };
        Check {
            key,
            name,
            value,
            unit,
            goal,
            phase,
            note,
        }
    }

    /// True if the check has a value and it reaches the target.
    pub fn passes(&self) -> bool {
        self.value.is_some_and(|v| self.goal.passes(v))
    }
}

/// The climate whose values a file of last values keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The run of the model.
    Run,
    /// The diagnostic climate.
    Diagnostic,
}

impl Source {
    fn file_name(self, face_size: usize) -> String {
        match self {
            Source::Run => format!("last-{face_size}.txt"),
            Source::Diagnostic => format!("last-diag-{face_size}.txt"),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Source::Run => "the Earth preset",
            Source::Diagnostic => "the diagnostic climate of the Earth preset",
        }
    }
}

/// The file of the last values of `source` on a grid.
pub fn last_path(source: Source, face_size: usize) -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/data/observations"))
        .join(source.file_name(face_size))
}

/// Reads rows `KEY VALUE`. Lines that start with `#` are comments.
pub fn parse_last(text: &str) -> Vec<(String, f64)> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (key, value) = l.split_once(char::is_whitespace)?;
            Some((key.to_owned(), value.trim().parse().ok()?))
        })
        .collect()
}

/// The last value of each check of `source` on a grid, by its key. A grid
/// with no file has no last values.
pub fn last_values(source: Source, face_size: usize) -> Result<Vec<(String, f64)>, String> {
    let path = last_path(source, face_size);
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(parse_last(text.as_str())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// The text of a file of last values: the old values with the values of
/// the checks in place of them.
pub fn last_text(
    source: Source,
    face_size: usize,
    old: &[(String, f64)],
    checks: &[Check],
) -> String {
    let mut rows: Vec<(String, f64)> = old.to_vec();
    for c in checks {
        let Some(v) = c.value else { continue };
        match rows.iter_mut().find(|(k, _)| k == c.key) {
            Some(row) => row.1 = v,
            None => rows.push((c.key.to_owned(), v)),
        }
    }
    let mut text = format!(
        "# The last value of each check of {} on the grid of {face_size}.\n\
         # A run must not make a check worse. {UPDATE_LAST}=1 writes the values of a run.\n",
        source.title()
    );
    for (k, v) in rows {
        text += &format!("{k} {v:.3}\n");
    }
    text
}

/// With `ISOTHERM_UPDATE_LAST=1`, writes the values of the checks to the
/// file of the last values of `source` on the grid. True if it wrote the
/// file.
pub fn update_last_values(
    source: Source,
    face_size: usize,
    checks: &[Check],
) -> Result<bool, String> {
    if !std::env::var(UPDATE_LAST).is_ok_and(|v| v == "1") {
        return Ok(false);
    }
    let text = last_text(source, face_size, &last_values(source, face_size)?, checks);
    let path = last_path(source, face_size);
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(true)
}

/// The absolute tolerance of the comparison with the last values. The run
/// does not change between platforms by more than rounding, but the file
/// keeps three decimals.
const LAST_TOLERANCE: f64 = 0.01;

/// The relative tolerance of the comparison with the last values.
const LAST_RELATIVE: f64 = 0.002;

fn last_of(last: &[(String, f64)], key: &str) -> Option<f64> {
    last.iter().find(|(k, _)| k == key).map(|(_, v)| *v)
}

/// The checks that fail, as lines of text. A check fails if it is worse
/// than its last value, or if its last value met the target and it misses
/// it now. A check with no value or no last value does not fail.
pub fn failures(checks: &[Check], last: &[(String, f64)]) -> Vec<String> {
    let mut out = Vec::new();
    for c in checks {
        let Some(value) = c.value else { continue };
        let misses = !c.goal.passes(value);
        let line = |why: String| format!("{}: {value:.3} {} {why}", c.name, c.unit);
        match last_of(last, c.key) {
            Some(l) if c.goal.worse(value, l) => {
                out.push(line(format!("is worse than the last value, {l:.3}")))
            }
            Some(l) if misses && c.goal.passes(l) => out.push(line(format!(
                "misses the target of {}, which the last value, {l:.3}, met",
                target_text(c)
            ))),
            _ => {}
        }
    }
    out
}

fn target_text(c: &Check) -> String {
    match c.goal {
        Goal::AtMost(t) => format!("≤ {t} {}", c.unit).trim_end().to_owned(),
        Goal::AtLeast(t) => format!("≥ {t} {}", c.unit).trim_end().to_owned(),
        Goal::NoWorse { .. } => "no worse".to_owned(),
    }
}

/// The checks as a table of text, one line for each check, with its value,
/// its first target, its phase, and its last value.
pub fn report(checks: &[Check], last: &[(String, f64)]) -> String {
    let mut lines = Vec::new();
    for c in checks {
        let mark = match (c.value, c.passes()) {
            (None, _) => "skip",
            (Some(_), true) => "pass",
            (Some(_), false) => "miss",
        };
        let value = c.value.map_or("—".to_owned(), |v| format!("{v:.3}"));
        let last = last_of(last, c.key).map_or("none".to_owned(), |v| format!("{v:.3}"));
        lines.push(format!(
            "{mark}  {:<70} {value:>9} {:<6} ({}, phase {}, last {last})  {}",
            c.name,
            c.unit,
            target_text(c),
            c.phase,
            c.key
        ));
        for note in c.note.lines() {
            lines.push(format!("      {note}"));
        }
    }
    lines.join("\n")
}

/// The checks as a table of tab-separated values, with a header row.
pub fn checks_tsv(checks: &[Check], last: &[(String, f64)]) -> String {
    let mut text = "key\tname\tvalue\tunit\tgoal\tphase\tlast\n".to_owned();
    let num = |v: Option<f64>| v.map_or("nan".to_owned(), |v| format!("{v:.3}"));
    for c in checks {
        text += &format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            c.key,
            c.name,
            num(c.value),
            c.unit,
            target_text(c),
            c.phase,
            num(last_of(last, c.key))
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(key: &'static str, goal: Goal, phase: u8, value: f64) -> Check {
        Check::new(key, key, "K", goal, phase, Ok(value))
    }

    #[test]
    fn a_check_fails_when_it_gets_worse_in_its_direction() {
        let last = vec![("a".to_owned(), 1.0), ("b".to_owned(), 0.5)];
        let checks = [
            check(
                "a",
                Goal::NoWorse {
                    higher_better: false,
                },
                3,
                1.2,
            ),
            check(
                "b",
                Goal::NoWorse {
                    higher_better: true,
                },
                3,
                0.6,
            ),
        ];
        let f = failures(&checks, &last);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].starts_with("a:"));
        let checks = [check(
            "b",
            Goal::NoWorse {
                higher_better: true,
            },
            3,
            0.4,
        )];
        assert_eq!(failures(&checks, &last).len(), 1);
        // Within the tolerance.
        let checks = [check(
            "a",
            Goal::NoWorse {
                higher_better: false,
            },
            3,
            1.005,
        )];
        assert!(failures(&checks, &last).is_empty());
    }

    #[test]
    fn a_check_fails_on_a_miss_only_after_it_met_its_target() {
        // A first miss is not a failure.
        let c = [check("a", Goal::AtLeast(0.7), PHASE + 1, 0.6)];
        assert!(failures(&c, &[]).is_empty());
        assert!(failures(&c, &[("a".to_owned(), 0.6)]).is_empty());
        // A last value that met the target, and a miss now within the
        // tolerance of it.
        let c = [check("a", Goal::AtLeast(0.7), PHASE + 1, 0.695)];
        assert_eq!(failures(&c, &[("a".to_owned(), 0.701)]).len(), 1);
        let c = [check("a", Goal::AtMost(2.0), PHASE, 2.5)];
        assert!(failures(&c, &[]).is_empty());
    }

    #[test]
    fn a_check_with_no_value_is_reported_and_does_not_fail() {
        let c = [Check::new(
            "a",
            "A",
            "K",
            Goal::AtMost(1.0),
            PHASE,
            Err("the run has no wind_east".to_owned()),
        )];
        assert!(failures(&c, &[("a".to_owned(), 0.5)]).is_empty());
        let text = report(&c, &[("a".to_owned(), 0.5)]);
        assert!(text.starts_with("skip"), "{text}");
        assert!(text.contains("last 0.500"), "{text}");
        assert!(text.contains("the run has no wind_east"), "{text}");
    }

    #[test]
    fn the_last_values_keep_old_keys_and_take_new_values() {
        let old = vec![("a".to_owned(), 1.0), ("gone".to_owned(), 2.0)];
        let checks = [
            check("a", Goal::AtMost(1.0), 2, 0.25),
            check("b", Goal::AtMost(1.0), 2, 3.0),
        ];
        let text = last_text(Source::Run, 64, &old, &checks);
        assert_eq!(
            parse_last(&text),
            vec![
                ("a".to_owned(), 0.25),
                ("gone".to_owned(), 2.0),
                ("b".to_owned(), 3.0)
            ]
        );
    }

    #[test]
    fn the_simulation_grid_has_a_file_of_last_values() {
        for source in [Source::Run, Source::Diagnostic] {
            assert!(last_path(source, 32).exists());
            assert!(!last_values(source, 32).unwrap().is_empty());
        }
    }
}
