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
