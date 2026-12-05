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
mod koppen;
mod reference;
mod regions;
pub mod stats;

pub use checks::{BASINS, LatLonBox, PAIRS, Pair, REGIONS, SOIL_FIELD_CAPACITY, checks};
pub use diagnose::{
    DIAGNOSIS_REGIONS, OutputDiagnosis, Region, RegionStats, SPEED_BANDS, SPEED_CLASSES, SpeedRow,
    WORST_CELLS, WorstCell, diagnose, diagnose_report, speeds, speeds_report, speeds_tsv,
    write_cells, write_grid,
};
pub use koppen::{KoppenScore, koppen, koppen_report};
pub use reference::{
    CellReference, Kind, MAGIC, PointReference, Reference, ReferenceField, parse_points,
    reference_dir,
};
pub use regions::{SCORE_REGIONS, regions_report};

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

    /// True if `value` is worse than `last` by more than the tolerance and
    /// the margin `margin`.
    pub fn worse(self, value: f64, last: f64, margin: f64) -> bool {
        let tolerance = LAST_TOLERANCE.max(LAST_RELATIVE * last.abs()).max(margin);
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

/// The file of the last values of a grid.
pub fn last_path(face_size: usize) -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/data/observations"))
        .join(format!("last-{face_size}.txt"))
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

/// The last value of each check on a grid, by its key. A grid with no
/// file has no last values.
pub fn last_values(face_size: usize) -> Result<Vec<(String, f64)>, String> {
    match std::fs::read_to_string(last_path(face_size)) {
        Ok(text) => Ok(parse_last(text.as_str())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", last_path(face_size).display())),
    }
}

/// The text of a file of last values: the old values with the values of
/// the checks in place of them.
pub fn last_text(face_size: usize, old: &[(String, f64)], checks: &[Check]) -> String {
    let mut rows: Vec<(String, f64)> = old.to_vec();
    for c in checks {
        let Some(v) = c.value else { continue };
        match rows.iter_mut().find(|(k, _)| k == c.key) {
            Some(row) => row.1 = v,
            None => rows.push((c.key.to_owned(), v)),
        }
    }
    let mut text = format!(
        "# The last value of each check of the Earth preset on the grid of {face_size}.\n\
         # A run must not make a check worse. {UPDATE_LAST}=1 writes the values of a run.\n"
    );
    for (k, v) in rows {
        text += &format!("{k} {v:.3}\n");
    }
    text
}

/// With `ISOTHERM_UPDATE_LAST=1`, writes the values of the checks to the
/// file of the last values of the grid. True if it wrote the file.
pub fn update_last_values(face_size: usize, checks: &[Check]) -> Result<bool, String> {
    if !std::env::var(UPDATE_LAST).is_ok_and(|v| v == "1") {
        return Ok(false);
    }
    let text = last_text(face_size, &last_values(face_size)?, checks);
    std::fs::write(last_path(face_size), text)
        .map_err(|e| format!("{}: {e}", last_path(face_size).display()))?;
    Ok(true)
}

/// The absolute tolerance of the comparison with the last values. The run
/// does not change between platforms by more than rounding, but the file
/// keeps three decimals.
const LAST_TOLERANCE: f64 = 0.01;

/// The relative tolerance of the comparison with the last values.
const LAST_RELATIVE: f64 = 0.002;

/// The smallest grid of the primitive-equation core. A run of the core is
/// chaotic, so its checks allow a margin for the noise from year to year.
pub const CORE_FACE_SIZE: usize = 64;

/// The margin of each check of the core: two times the spread of the check
/// over three runs of the Earth at 128 with the same model, a cold run and
/// two warm runs of 8 years after it. A check that is not in the table has
/// no margin.
const CORE_MARGINS: &[(&str, f64)] = &[
    ("global_mean", 0.71),
    ("land_range", 0.89),
    ("sea_range", 0.2),
    ("ice_north_max", 18.0),
    ("ice_north_min", 27.0),
    ("ice_south_max", 4.2),
    ("land_cells", 0.2),
    ("land_cells_month", 0.29),
    ("sea_cells", 0.14),
    ("land_points", 0.2),
    ("precip_land_cells", 0.11),
    ("precip_sea_cells", 0.068),
    ("pressure_land_cells", 0.58),
    ("pressure_sea_cells", 0.42),
    ("wind_land_cells", 0.045),
    ("wind_sea_cells", 0.073),
    ("cloud_land_cells", 0.0041),
    ("cloud_sea_cells", 0.0081),
    ("sst_cells", 0.17),
    ("dew_point_land_cells", 0.27),
    ("dew_point_sea_cells", 0.31),
    ("snowfall_land_cells", 0.0081),
    ("snowfall_sea_cells", 0.0021),
    ("soil_water_cells", 2.8),
    ("runoff_cells", 0.12),
    ("precip_bias_sahara", 0.55),
    ("precip_bias_arabia", 0.36),
    ("precip_bias_australia", 0.74),
    ("precip_bias_amazon", 0.93),
    ("precip_bias_india", 0.28),
    ("precip_bias_central_asia", 0.14),
    ("precip_peak_jan", 12.0),
    ("precip_peak_jul", 20.0),
    ("precip_land_pattern", 0.14),
    ("precip_land_season", 5.5),
    ("pressure_high_south", 1.1),
    ("wind_sign_north", 7.7),
    ("wind_sign_south", 0.85),
    ("wind_pattern", 0.13),
    ("sst_year", 0.17),
    ("current_pattern", 0.033),
    ("wbc_north_atlantic", 0.63),
    ("wbc_north_pacific", 0.11),
    ("wbc_south_atlantic", 0.67),
    ("wbc_indian", 1.8),
    ("wbc_south_pacific", 1.1),
    ("koppen_main", 4.3),
    ("koppen_full", 3.3),
    ("koppen_map_main", 4.4),
    ("koppen_map_full", 3.3),
];

/// The margin of the check `key` on the grid `face_size`.
pub fn margin(key: &str, face_size: usize) -> f64 {
    if face_size < CORE_FACE_SIZE {
        return 0.0;
    }
    CORE_MARGINS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(0.0, |(_, m)| *m)
}

fn last_of(last: &[(String, f64)], key: &str) -> Option<f64> {
    last.iter().find(|(k, _)| k == key).map(|(_, v)| *v)
}

/// The checks that fail, as lines of text. A check fails if it is worse
/// than its last value by more than its margin on the grid `face_size`, or
/// if its last value met the target and it misses it now by more than the
/// margin. A check with no value or no last value does not fail.
pub fn failures(checks: &[Check], last: &[(String, f64)], face_size: usize) -> Vec<String> {
    let mut out = Vec::new();
    for c in checks {
        let Some(value) = c.value else { continue };
        let misses = !c.goal.passes(value);
        let m = margin(c.key, face_size);
        let line = |why: String| format!("{}: {value:.3} {} {why}", c.name, c.unit);
        match last_of(last, c.key) {
            Some(l) if c.goal.worse(value, l, m) => {
                out.push(line(format!("is worse than the last value, {l:.3}")))
            }
            Some(l) if misses && c.goal.passes(l) && (value - l).abs() > m => {
                out.push(line(format!(
                    "misses the target of {}, which the last value, {l:.3}, met",
                    target_text(c)
                )))
            }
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
        let f = failures(&checks, &last, 32);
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
        assert_eq!(failures(&checks, &last, 32).len(), 1);
        // Within the tolerance.
        let checks = [check(
            "a",
            Goal::NoWorse {
                higher_better: false,
            },
            3,
            1.005,
        )];
        assert!(failures(&checks, &last, 32).is_empty());
    }

    #[test]
    fn a_check_of_the_core_allows_the_noise_from_year_to_year() {
        let c = [check("koppen_main", Goal::AtLeast(70.0), PHASE + 1, 57.0)];
        let last = [("koppen_main".to_owned(), 59.0)];
        // Worse by 2 points: a failure on the preview, noise on the core.
        assert_eq!(failures(&c, &last, 32).len(), 1);
        assert!(failures(&c, &last, CORE_FACE_SIZE).is_empty());
        assert!(failures(&c, &last, 256).is_empty());
        // Worse by more than the margin.
        let c = [check("koppen_main", Goal::AtLeast(70.0), PHASE + 1, 54.0)];
        assert_eq!(failures(&c, &last, 128).len(), 1);
        // A met target that a run of the core misses within the margin.
        let c = [check("global_mean", Goal::AtMost(0.5), PHASE, 0.7)];
        let last = [("global_mean".to_owned(), 0.4)];
        assert_eq!(failures(&c, &last, 32).len(), 1);
        assert!(failures(&c, &last, 64).is_empty());
        assert_eq!(margin("koppen_main", 32), 0.0);
        assert_eq!(margin("no_such_check", 128), 0.0);
    }

    #[test]
    fn a_check_fails_on_a_miss_only_after_it_met_its_target() {
        // A first miss is not a failure.
        let c = [check("a", Goal::AtLeast(0.7), PHASE + 1, 0.6)];
        assert!(failures(&c, &[], 32).is_empty());
        assert!(failures(&c, &[("a".to_owned(), 0.6)], 32).is_empty());
        // A last value that met the target, and a miss now within the
        // tolerance of it.
        let c = [check("a", Goal::AtLeast(0.7), PHASE + 1, 0.695)];
        assert_eq!(failures(&c, &[("a".to_owned(), 0.701)], 32).len(), 1);
        let c = [check("a", Goal::AtMost(2.0), PHASE, 2.5)];
        assert!(failures(&c, &[], 32).is_empty());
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
        assert!(failures(&c, &[("a".to_owned(), 0.5)], 32).is_empty());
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
        let text = last_text(64, &old, &checks);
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
    fn each_grid_has_a_file_of_last_values() {
        for n in [32, 64, 128, 256] {
            assert!(last_path(n).exists(), "{n}");
            last_values(n).unwrap();
        }
    }
}
