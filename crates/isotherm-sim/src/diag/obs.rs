//! Observed fields in place of a stage, to score each stage alone. The
//! variable `DIAG_OBS` lists the fields (`t`, `sst`, `p`, `wind`), and
//! `DIAG_OBS_DIR` is a checks directory with the reference files of the
//! same grid.

use std::collections::HashMap;

/// Whether `DIAG_OBS` lists `name`.
pub fn wanted(name: &str) -> bool {
    std::env::var("DIAG_OBS")
        .map(|v| v.split(',').any(|s| s.trim() == name))
        .unwrap_or(false)
}

/// The twelve months of `reference-<name>.tsv`, NaN where the file has no
/// value.
pub fn field(name: &str, cells: usize) -> [Vec<f64>; 12] {
    let dir = std::env::var("DIAG_OBS_DIR").expect("DIAG_OBS_DIR");
    let path = format!("{dir}/reference-{name}.tsv");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut lines = text.lines();
    let head: Vec<&str> = lines.next().expect("header").split('\t').collect();
    let col: HashMap<&str, usize> = head.iter().enumerate().map(|(k, h)| (*h, k)).collect();
    let months = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let mut out: [Vec<f64>; 12] = std::array::from_fn(|_| vec![f64::NAN; cells]);
    for line in lines {
        let v: Vec<&str> = line.split('\t').collect();
        let i: usize = v[col["cell"]].parse().expect("cell");
        for (m, name) in months.iter().enumerate() {
            out[m][i] = v[col[name]].parse().unwrap_or(f64::NAN);
        }
    }
    out
}
