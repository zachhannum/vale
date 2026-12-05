//! A set of experiments: cold runs of one world, each with its own
//! constants, in parallel processes, and one table of their checks.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use isotherm_sim::Params;
use isotherm_sim::tunable::{parse_setting, tunable};

use crate::cli::Args;

/// One experiment: a name and the values of its constants.
#[derive(Clone, Debug, PartialEq)]
pub struct Experiment {
    pub name: String,
    pub settings: Vec<(String, f64)>,
}

/// Reads one experiment from a line `NAME [CONSTANT=VALUE]...`. The
/// constants must be tunable and inside their ranges.
pub fn parse_experiment(line: &str) -> Result<Experiment, String> {
    let mut words = line.split_whitespace();
    let name = words.next().ok_or("an experiment has no name")?;
    if name.contains('=') {
        return Err(format!("{line}: an experiment starts with its name"));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    {
        return Err(format!(
            "{name}: a name has only letters, digits, '-', '_', and '.'"
        ));
    }
    let settings = words.map(parse_setting).collect::<Result<Vec<_>, _>>()?;
    Params::earth().with_settings(&settings)?;
    Ok(Experiment {
        name: name.to_owned(),
        settings,
    })
}

/// Reads the experiments of a file, one on each line. Lines that start with
/// `#` and empty lines are skipped.
pub fn parse_experiments(text: &str) -> Result<Vec<Experiment>, String> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(parse_experiment)
        .collect()
}

/// The experiments of the arguments: those of `--experiments`, then those
/// of `--experiment`. Two experiments must not have the same name.
pub fn of_args(args: &Args) -> Result<Vec<Experiment>, String> {
    let mut all = Vec::new();
    if let Some(path) = &args.experiments {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        all.extend(parse_experiments(&text)?);
    }
    for line in &args.experiment {
        all.push(parse_experiment(line)?);
    }
    let mut names = BTreeSet::new();
    for e in &all {
        if !names.insert(e.name.as_str()) {
            return Err(format!("two experiments are named {}", e.name));
        }
    }
    Ok(all)
}

/// The number of runs at the same time: all cores but four, unless
/// `--jobs` gives it.
pub fn jobs(args: &Args, runs: usize) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    args.jobs
        .unwrap_or_else(|| cores.saturating_sub(4))
        .clamp(1, runs.max(1))
}

/// How a run ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// The run ended, and no check got worse than its last value.
    Ok,
    /// The run ended, and a check got worse than its last value.
    Worse,
    /// The run failed, with the last line of its log.
    Failed(String),
}

impl Outcome {
    fn text(&self) -> String {
        match self {
            Outcome::Ok => "ok".to_owned(),
            Outcome::Worse => "worse".to_owned(),
            Outcome::Failed(why) => format!("failed: {why}"),
        }
    }
}

/// The result of one experiment.
#[derive(Clone, Debug, PartialEq)]
pub struct RunResult {
    pub outcome: Outcome,
    /// The first line of the summary of the run, for example
    /// "stable at year 21: global mean 14.2 °C, ...".
    pub summary: String,
    /// The text of `checks.tsv`, or empty.
    pub checks: String,
}

/// The arguments of the process of one experiment.
fn run_args(args: &Args, e: &Experiment, years: u64) -> Vec<String> {
    // The experiments run only the preset, which has no world file, so no
    // run saves a world.
    let mut out = vec!["--preset".to_owned(), "earth".to_owned()];
    out.extend([
        "--grid".to_owned(),
        args.grid.to_string(),
        "--run-years".to_owned(),
        years.to_string(),
        "--score-observations".to_owned(),
        "--score-koppen".to_owned(),
    ]);
    for (name, value) in &e.settings {
        out.extend(["--set".to_owned(), format!("{name}={value}")]);
    }
    out
}

/// Runs one experiment in its own process. The checks go to `out/NAME`,
/// and the log to `out/NAME.log`.
fn run_one(args: &Args, e: &Experiment, years: u64, out: &Path) -> RunResult {
    let failed = |why: String| RunResult {
        outcome: Outcome::Failed(why),
        summary: String::new(),
        checks: String::new(),
    };
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => return failed(e.to_string()),
    };
    let checks_dir = out.join(&e.name);
    if let Err(why) = clear(&checks_dir) {
        return failed(why);
    }
    let output = Command::new(exe)
        .args(run_args(args, e, years))
        .env("ISOTHERM_CHECKS_DIR", &checks_dir)
        .env_remove(isotherm_sim::observations::UPDATE_LAST)
        .output();
    let output = match output {
        Ok(o) => o,
        Err(e) => return failed(e.to_string()),
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let log = format!("{stdout}\n{stderr}");
    let _ = std::fs::write(out.join(format!("{}.log", e.name)), &log);
    result(
        &checks_dir,
        args.grid,
        output.status.success(),
        &stdout,
        &stderr,
    )
}

/// Removes the checks of an earlier run from `checks_dir`.
fn clear(checks_dir: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(checks_dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("{}: {e}", checks_dir.display())),
    }
}

/// The result of a run of the preset at the grid `grid` that wrote its
/// checks to `checks_dir`, from its exit status and its output.
fn result(checks_dir: &Path, grid: usize, success: bool, stdout: &str, stderr: &str) -> RunResult {
    let summary = stdout
        .lines()
        .find(|l| l.contains("global mean"))
        .unwrap_or("")
        .to_owned();
    let path = checks_dir
        .join(crate::warm::preset_name(grid))
        .join("checks.tsv");
    let checks = std::fs::read_to_string(path).unwrap_or_default();
    let outcome = if checks.is_empty() {
        let last = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("no checks")
            .to_owned();
        Outcome::Failed(last)
    } else if success {
        Outcome::Ok
    } else {
        Outcome::Worse
    };
    RunResult {
        outcome,
        summary,
        checks,
    }
}

/// Runs the experiments, `jobs` at a time, and returns the result of each,
/// in the order of the experiments.
pub fn run_all(
    args: &Args,
    experiments: &[Experiment],
    years: u64,
    jobs: usize,
    out: &Path,
) -> Result<Vec<RunResult>, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let next = Mutex::new(0usize);
    let results: Mutex<Vec<Option<RunResult>>> = Mutex::new(vec![None; experiments.len()]);
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let k = {
                        let mut n = next.lock().unwrap_or_else(|e| e.into_inner());
                        let k = *n;
                        *n += 1;
                        k
                    };
                    let Some(e) = experiments.get(k) else { break };
                    eprintln!("start {}", e.name);
                    let result = run_one(args, e, years, out);
                    eprintln!("end {}: {}", e.name, result.outcome.text());
                    results.lock().unwrap_or_else(|e| e.into_inner())[k] = Some(result);
                }
            });
        }
    });
    Ok(results
        .into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .into_iter()
        .map(|r| r.expect("each experiment ran"))
        .collect())
}

/// One row of `checks.tsv`.
struct Row {
    key: String,
    name: String,
    value: String,
    unit: String,
    goal: String,
    last: String,
}

fn rows(checks: &str) -> Vec<Row> {
    checks
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() >= 7).then(|| Row {
                key: f[0].to_owned(),
                name: f[1].to_owned(),
                value: f[2].to_owned(),
                unit: f[3].to_owned(),
                goal: f[4].to_owned(),
                last: f[6].to_owned(),
            })
        })
        .collect()
}

/// True if `value` meets the goal text of `checks.tsv`: "≤ T unit",
/// "≥ T unit", or "no worse".
fn meets(goal: &str, value: f64) -> bool {
    let target = |rest: &str| {
        rest.split_whitespace()
            .next()
            .and_then(|t| t.parse::<f64>().ok())
    };
    if let Some(rest) = goal.strip_prefix('≤') {
        target(rest).is_none_or(|t| value <= t)
    } else if let Some(rest) = goal.strip_prefix('≥') {
        target(rest).is_none_or(|t| value >= t)
    } else {
        true
    }
}

/// The table of the experiments as tab-separated values: a column for each
/// run, and a row for each constant that an experiment sets, the outcome,
/// the summary, the count of the checks that meet their targets, and each
/// check, with its unit, its target, and its last value.
pub fn table(experiments: &[Experiment], results: &[RunResult]) -> String {
    let earth = Params::earth();
    let mut text = "key\tname\tunit\ttarget\tlast".to_owned();
    for e in experiments {
        text += &format!("\t{}", e.name);
    }
    text.push('\n');
    let mut constants: Vec<&str> = Vec::new();
    for e in experiments {
        for (name, _) in &e.settings {
            if !constants.contains(&name.as_str()) {
                constants.push(name);
            }
        }
    }
    for name in constants {
        let t = tunable(name).expect("the experiments were checked");
        let range = format!("{} to {}", t.min, t.max);
        let tuned = if t.tuned { "tuned" } else { "source" };
        text += &format!("{name}\tconstant\t{tuned}\t{range}\t{}", (t.get)(&earth));
        for e in experiments {
            let v = e.settings.iter().rev().find(|(n, _)| n == name);
            text += &format!("\t{}", v.map_or((t.get)(&earth), |(_, v)| *v));
        }
        text.push('\n');
    }
    let tables: Vec<Vec<Row>> = results.iter().map(|r| rows(&r.checks)).collect();
    text += "outcome\toutcome\t\t\t";
    for r in results {
        text += &format!("\t{}", r.outcome.text());
    }
    text += "\nsummary\tsummary\t\t\t";
    for r in results {
        text += &format!("\t{}", r.summary);
    }
    text += "\nmet\tChecks that meet their targets\t\t\t";
    for t in &tables {
        let met = t
            .iter()
            .filter(|row| row.value.parse::<f64>().is_ok_and(|v| meets(&row.goal, v)))
            .filter(|row| row.goal != "no worse")
            .count();
        let with_target = t.iter().filter(|row| row.goal != "no worse").count();
        text += &format!("\t{met}/{with_target}");
    }
    text.push('\n');
    // The checks in the order of the first run that has them.
    let mut keys: Vec<&Row> = Vec::new();
    for t in &tables {
        for row in t {
            if !keys.iter().any(|k| k.key == row.key) {
                keys.push(row);
            }
        }
    }
    for k in keys {
        text += &format!("{}\t{}\t{}\t{}\t{}", k.key, k.name, k.unit, k.goal, k.last);
        for t in &tables {
            let v = t.iter().find(|row| row.key == k.key);
            text += &format!("\t{}", v.map_or("", |row| row.value.as_str()));
        }
        text.push('\n');
    }
    text
}

/// The table as aligned text, with the key, the target, the last value,
/// and the value of each run.
pub fn table_text(tsv: &str) -> String {
    let rows: Vec<Vec<&str>> = tsv
        .lines()
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let mut row = vec![f[0]];
            row.extend(f.iter().skip(3).copied());
            row
        })
        .collect();
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns)
        .map(|c| {
            rows.iter()
                .filter(|r| r.first() != Some(&"summary"))
                .filter_map(|r| r.get(c))
                .map(|s| s.chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let mut out = Vec::new();
    for r in &rows {
        if r.first() == Some(&"summary") {
            continue;
        }
        let cells: Vec<String> = r
            .iter()
            .enumerate()
            .map(|(c, s)| format!("{s:<w$}", w = widths[c]))
            .collect();
        out.push(cells.join("  ").trim_end().to_owned());
    }
    out.join("\n")
}

/// Runs the experiments of the arguments, writes the table to `--table`,
/// and returns the table as text.
pub fn run(args: &Args) -> Result<String, String> {
    let experiments = of_args(args)?;
    if experiments.is_empty() {
        return Err("There are no experiments.".to_owned());
    }
    let years = args.run_years.ok_or("Give the years with --run-years.")?;
    let jobs = jobs(args, experiments.len());
    let out = args
        .experiments_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from("target/isotherm/experiments"));
    eprintln!(
        "{} experiments, {jobs} at a time, in {}",
        experiments.len(),
        out.display()
    );
    let results = run_all(args, &experiments, years, jobs, &out)?;
    let tsv = table(&experiments, &results);
    let path = out.join("table.tsv");
    std::fs::write(&path, &tsv).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut text = table_text(&tsv);
    for (e, r) in experiments.iter().zip(&results) {
        text += &format!("\n{}: {}", e.name, r.summary);
    }
    text += &format!("\nwrote {}", path.display());
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn parses_a_file_of_experiments() {
        let text = "# the base\nbase\n\nwet relative_humidity=0.85 rain_humidity=0.83 # wetter\n";
        let e = parse_experiments(text).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].name, "base");
        assert!(e[0].settings.is_empty());
        assert_eq!(
            e[1].settings,
            vec![
                ("relative_humidity".to_owned(), 0.85),
                ("rain_humidity".to_owned(), 0.83)
            ]
        );
    }

    #[test]
    fn rejects_a_value_outside_its_range_and_a_bad_name() {
        assert!(parse_experiment("dry relative_humidity=0.2").is_err());
        assert!(parse_experiment("x lapse_k_per_m=0.006").is_err());
        assert!(parse_experiment("rain_spread=0.2").is_err());
        assert!(parse_experiment("a/b").is_err());
    }

    #[test]
    fn rejects_two_experiments_with_one_name() {
        let args = Args::parse_from([
            "isotherm-app",
            "--preset",
            "earth",
            "--run-years",
            "1",
            "--experiment",
            "a",
            "--experiment",
            "a rain_spread=0.2",
        ]);
        assert!(of_args(&args).unwrap_err().contains("two experiments"));
    }

    #[test]
    fn constants_and_experiments_need_the_preset() {
        let years = ["--run-years", "1"];
        for extra in [
            ["--set", "rain_spread=0.2"],
            ["--experiment", "base"],
            ["--experiments", "x.txt"],
        ] {
            for world in [&[][..], &["--project", "x.gpkg"][..]] {
                let argv = ["isotherm-app"]
                    .iter()
                    .chain(world)
                    .chain(&years)
                    .chain(&extra);
                assert!(Args::try_parse_from(argv).is_err(), "{extra:?} {world:?}");
            }
            let argv = ["isotherm-app", "--preset", "earth"]
                .iter()
                .chain(&years)
                .chain(&extra);
            assert!(Args::try_parse_from(argv).is_ok(), "{extra:?}");
        }
    }

    #[test]
    fn the_process_of_a_run_gets_its_constants() {
        let args = Args::parse_from(["isotherm-app", "--preset", "earth", "--run-years", "30"]);
        let e = parse_experiment("x rain_spread=0.2").unwrap();
        let a = run_args(&args, &e, 30);
        let child = Args::parse_from(std::iter::once("isotherm-app".to_owned()).chain(a));
        assert_eq!(child.settings, vec![("rain_spread".to_owned(), 0.2)]);
        assert_eq!(child.grid, 32);
        assert_eq!(child.run_years, Some(30));
        assert!(child.score_observations && child.score_koppen);
    }

    #[test]
    fn a_failed_run_does_not_report_the_checks_of_an_earlier_run() {
        let dir = std::env::temp_dir().join(format!("isotherm-exp-{}", std::process::id()));
        let checks_dir = dir.join("x");
        for grid in [32, 64] {
            let stale = checks_dir.join(crate::warm::preset_name(grid));
            std::fs::create_dir_all(&stale).unwrap();
            std::fs::write(stale.join("checks.tsv"), checks(["1.000", "2.000"])).unwrap();
        }
        // A run at another grid does not read the checks of 32.
        std::fs::remove_dir_all(checks_dir.join(crate::warm::preset_name(32))).unwrap();
        let other = result(&checks_dir, 32, false, "", "error: x");
        assert_eq!(other.outcome, Outcome::Failed("error: x".to_owned()));
        // A new run clears the checks of the earlier run.
        clear(&checks_dir).unwrap();
        let failed = result(&checks_dir, 64, false, "", "panic");
        assert_eq!(failed.outcome, Outcome::Failed("panic".to_owned()));
        assert!(failed.checks.is_empty());
        clear(&checks_dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_jobs_leave_cores_free_and_do_not_pass_the_runs() {
        let mut args = Args::parse_from(["isotherm-app"]);
        assert!(jobs(&args, 1000) >= 1);
        assert_eq!(jobs(&args, 1), 1);
        args.jobs = Some(3);
        assert_eq!(jobs(&args, 10), 3);
    }

    fn checks(values: [&str; 2]) -> String {
        format!(
            "key\tname\tvalue\tunit\tgoal\tphase\tlast\n\
             a\tCheck a\t{}\tK\t≤ 2 K\t3\t1.500\n\
             b\tCheck b\t{}\t%\tno worse\t3\t50.000\n",
            values[0], values[1]
        )
    }

    #[test]
    fn the_table_has_a_column_for_each_run_and_a_row_for_each_check() {
        let experiments = vec![
            parse_experiment("base").unwrap(),
            parse_experiment("wet rain_spread=0.2").unwrap(),
            parse_experiment("broken").unwrap(),
        ];
        let results = vec![
            RunResult {
                outcome: Outcome::Ok,
                summary: "stable at year 20".to_owned(),
                checks: checks(["1.000", "40.000"]),
            },
            RunResult {
                outcome: Outcome::Worse,
                summary: "year 30".to_owned(),
                checks: checks(["3.000", "60.000"]),
            },
            RunResult {
                outcome: Outcome::Failed("panic".to_owned()),
                summary: String::new(),
                checks: String::new(),
            },
        ];
        let tsv = table(&experiments, &results);
        let line = |key: &str| {
            tsv.lines()
                .find(|l| l.starts_with(&format!("{key}\t")))
                .unwrap()
                .split('\t')
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        assert_eq!(line("key")[5..], ["base", "wet", "broken"]);
        assert_eq!(line("rain_spread")[5..], ["0.15", "0.2", "0.15"]);
        assert_eq!(line("outcome")[5..], ["ok", "worse", "failed: panic"]);
        assert_eq!(line("met")[5..], ["1/1", "0/1", "0/0"]);
        assert_eq!(line("a")[1..5], ["Check a", "K", "≤ 2 K", "1.500"]);
        assert_eq!(line("a")[5..], ["1.000", "3.000", ""]);
        assert_eq!(line("b")[5..], ["40.000", "60.000", ""]);
        assert!(table_text(&tsv).contains("rain_spread"));
    }
}
