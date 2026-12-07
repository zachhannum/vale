//! Loop switches of R17, read once from the environment. Removed before the PR.
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

static CACHE: OnceLock<Mutex<HashMap<&'static str, Option<Vec<f64>>>>> = OnceLock::new();

/// The values of `ISOTHERM_<name>`, comma separated, or `None`.
pub fn get(name: &'static str) -> Option<Vec<f64>> {
    let mut m = CACHE.get_or_init(Default::default).lock().unwrap();
    m.entry(name)
        .or_insert_with(|| {
            std::env::var(format!("ISOTHERM_{name}"))
                .ok()
                .map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect())
        })
        .clone()
}

/// The first value of `ISOTHERM_<name>`, or `default`.
pub fn or(name: &'static str, default: f64) -> f64 {
    get(name)
        .and_then(|v| v.first().copied())
        .unwrap_or(default)
}

static DUMP: Mutex<Option<(usize, Vec<[f64; 8]>, usize)>> = Mutex::new(None);

/// Accumulates the DJF means of the fields of the damped mode, and writes them after each February.
#[allow(clippy::too_many_arguments)]
pub fn dump_mode(
    path: &str,
    grid: &crate::grid::Grid,
    raw: &[f64],
    forcing: &[f64],
    rhs: &[f64],
    rate: f64,
    eta: &[f64],
    p: &[f64],
    wind: &[crate::grid::Vector],
) {
    let mut g = DUMP.lock().unwrap();
    let (calls, sums, count) = g.get_or_insert_with(|| (0, vec![[0.0; 8]; grid.len()], 0));
    let day = *calls % 360;
    *calls += 1;
    let month = day / 30;
    if month == 11 || month < 2 {
        for i in 0..grid.len() {
            let c = grid.center(i);
            let (e, n) = crate::circulation::east_north(c);
            let w = wind[i];
            let dot = |a: crate::grid::Vector, b: crate::grid::Vector| {
                a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
            };
            let v = [
                raw[i],
                forcing[i],
                rhs[i] / rate,
                eta[i],
                p[i] / 100.0,
                dot(w, e),
                dot(w, n),
                0.0,
            ];
            for k in 0..8 {
                sums[i][k] += v[k];
            }
        }
        *count += 1;
    }
    if day == 59 && *count > 0 {
        let mut out = String::from("cell\tlat\tlon\traw\tforcing\teta_e\teta\tp_hpa\tu\tv\n");
        for i in 0..grid.len() {
            let (lat, lon) = grid.lat_lon(i);
            let m: Vec<String> = sums[i][..7]
                .iter()
                .map(|x| format!("{:.3}", x / *count as f64))
                .collect();
            out += &format!(
                "{i}\t{:.2}\t{:.2}\t{}\n",
                lat.to_degrees(),
                lon.to_degrees(),
                m.join("\t")
            );
        }
        let _ = std::fs::write(path, out);
        for s in sums.iter_mut() {
            *s = [0.0; 8];
        }
        *count = 0;
    }
}

type FieldSums = (Vec<Vec<f64>>, [usize; 2]);
static FIELDS: Mutex<Option<FieldSums>> = Mutex::new(None);

/// Accumulates the DJF and JJA means of fields of each cell, and writes them
/// at the end of each year to `path`.
pub fn dump_fields(
    path: &str,
    grid: &crate::grid::Grid,
    month: usize,
    end_of_year: bool,
    names: &[&str],
    fields: &[&[f64]],
) {
    let mut g = FIELDS.lock().unwrap();
    let k = fields.len();
    let (sums, count) = g.get_or_insert_with(|| (vec![vec![0.0; 2 * k]; grid.len()], [0, 0]));
    let season = match month {
        11 | 0 | 1 => Some(0),
        5..=7 => Some(1),
        _ => None,
    };
    if let Some(s) = season {
        for i in 0..grid.len() {
            for (f, x) in fields.iter().enumerate() {
                sums[i][s * k + f] += x[i];
            }
        }
        count[s] += 1;
    }
    if end_of_year && count[0] > 0 && count[1] > 0 {
        let mut out = String::from("cell\tlat\tlon");
        for s in ["djf", "jja"] {
            for n in names {
                out += &format!("\t{n}_{s}");
            }
        }
        out += "\n";
        for i in 0..grid.len() {
            let (lat, lon) = grid.lat_lon(i);
            out += &format!("{i}\t{:.2}\t{:.2}", lat.to_degrees(), lon.to_degrees());
            for s in 0..2 {
                for f in 0..k {
                    out += &format!("\t{:.4e}", sums[i][s * k + f] / count[s] as f64);
                }
            }
            out += "\n";
        }
        let _ = std::fs::write(path, out);
        for s in sums.iter_mut() {
            s.fill(0.0);
        }
        *count = [0, 0];
    }
}

static YEAR: Mutex<Option<(Vec<Vec<f64>>, usize)>> = Mutex::new(None);

/// Accumulates the yearly means of the fields, and writes them at the end of each year.
pub fn dump_year(
    path: &str,
    grid: &crate::grid::Grid,
    land: &[bool],
    end_of_year: bool,
    names: &[&str],
    fields: &[&[f64]],
) {
    let mut g = YEAR.lock().unwrap();
    let k = fields.len();
    let (sums, count) = g.get_or_insert_with(|| (vec![vec![0.0; k]; grid.len()], 0));
    for (i, s) in sums.iter_mut().enumerate() {
        for (f, x) in fields.iter().enumerate() {
            s[f] += x[i];
        }
    }
    *count += 1;
    if end_of_year {
        let mut out = String::from("cell\tlat\tlon\tland\tarea");
        for n in names {
            out += &format!("\t{n}");
        }
        out += "\n";
        for (i, s) in sums.iter().enumerate() {
            let (lat, lon) = grid.lat_lon(i);
            out += &format!(
                "{i}\t{:.2}\t{:.2}\t{}\t{:.5e}",
                lat.to_degrees(),
                lon.to_degrees(),
                u8::from(land[i]),
                grid.area(i)
            );
            for x in s {
                out += &format!("\t{:.4e}", x / *count as f64);
            }
            out += "\n";
        }
        let _ = std::fs::write(path, out);
        for s in sums.iter_mut() {
            s.fill(0.0);
        }
        *count = 0;
    }
}
