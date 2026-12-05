//! The scores of a run in a few regions: the agreement of the Köppen main
//! classes, the error of the temperature by season, the precipitation against
//! the observations, and the month of the peak of the precipitation.

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use super::checks::{Cells, pair};
use super::diagnose::Region;
use super::{Kind, LatLonBox, Reference, RunMeans, koppen};

const fn region(
    name: &'static str,
    south: f64,
    north: f64,
    west: f64,
    east: f64,
    kind: Kind,
) -> Region {
    Region {
        name,
        area: LatLonBox {
            south,
            north,
            west,
            east,
        },
        kind: Some(kind),
        min_height_m: None,
        max_height_m: None,
    }
}

/// The regions of the score.
pub const SCORE_REGIONS: [Region; 6] = [
    region("Deccan", 8.0, 24.0, 72.0, 84.0, Kind::Land),
    region("Great Plains", 30.0, 49.0, -105.0, -95.0, Kind::Land),
    region("Patagonia", -56.0, -38.0, -76.0, -63.0, Kind::Land),
    region("Western Argentina", -38.0, -22.0, -70.0, -62.0, Kind::Land),
    region("Northeast Brazil", -15.0, -2.0, -45.0, -35.0, Kind::Land),
    region("North Atlantic", 30.0, 60.0, -60.0, -10.0, Kind::Sea),
];

const SEASONS: [(&str, [usize; 3]); 4] = [
    ("DJF", [11, 0, 1]),
    ("MAM", [2, 3, 4]),
    ("JJA", [5, 6, 7]),
    ("SON", [8, 9, 10]),
];

/// The month of the first harmonic of twelve monthly values, from 0 at the
/// middle of January.
fn phase_month(m: &[f64; 12]) -> f64 {
    let (mut s, mut c) = (0.0, 0.0);
    for (k, v) in m.iter().enumerate() {
        let a = TAU * k as f64 / 12.0;
        s += v * a.sin();
        c += v * a.cos();
    }
    (s.atan2(c) / TAU * 12.0).rem_euclid(12.0)
}

fn argmax(m: &[f64; 12]) -> usize {
    (0..12).max_by(|&a, &b| m[a].total_cmp(&m[b])).unwrap_or(0)
}

/// The text of the regional scores of a run.
pub fn regions_report(run: &RunMeans, reference: &Reference) -> Result<String, String> {
    let c = Cells::new(run, reference)?;
    let t = pair(&c, "temperature")?;
    let p = pair(&c, "precipitation")?;
    let score = koppen(run, reference).ok();
    let ref_classes = reference.classes();
    let kind = |i: usize| if c.land[i] { Kind::Land } else { Kind::Sea };
    let mut out = vec!["Regions".to_owned()];
    for r in &SCORE_REGIONS {
        let cells: Vec<usize> = (0..c.area.len())
            .filter(|&i| {
                (c.land[i] || c.sea[i]) && r.selects(c.lat[i], c.lon[i], kind(i), c.run.height_m[i])
            })
            .collect();
        if cells.is_empty() {
            out.push(format!("{}: no cells", r.name));
            continue;
        }
        // The area-weighted monthly means of the model and the observations.
        let monthly = |plane: &Vec<Vec<f64>>| -> [f64; 12] {
            std::array::from_fn(|k| {
                let (mut s, mut w) = (0.0, 0.0);
                for &i in &cells {
                    let v = plane[k][i];
                    if v.is_finite() {
                        s += c.area[i] * v;
                        w += c.area[i];
                    }
                }
                if w > 0.0 { s / w } else { f64::NAN }
            })
        };
        let (tm, to) = (monthly(&t.model[0]), monthly(&t.obs[0]));
        let (pm, po) = (monthly(&p.model[0]), monthly(&p.obs[0]));
        let mean =
            |m: &[f64; 12], ks: &[usize]| ks.iter().map(|&k| m[k]).sum::<f64>() / ks.len() as f64;
        let all: Vec<usize> = (0..12).collect();
        let mut line = format!("{} ({} cells)", r.name, cells.len());
        line += &format!(", T error year {:+.1} K", mean(&tm, &all) - mean(&to, &all));
        for (name, ks) in SEASONS {
            line += &format!(" {name} {:+.1}", mean(&tm, &ks) - mean(&to, &ks));
        }
        line += &format!(
            ", rain {:.2} against {:.2} mm/day",
            mean(&pm, &all),
            mean(&po, &all)
        );
        for (name, ks) in SEASONS {
            line += &format!(" {name} {:.2}/{:.2}", mean(&pm, &ks), mean(&po, &ks));
        }
        line += &format!(
            ", rain peak month {} against {} (phase {:.1} against {:.1}, lag {:+.1})",
            argmax(&pm) + 1,
            argmax(&po) + 1,
            phase_month(&pm) + 1.0,
            phase_month(&po) + 1.0,
            ((phase_month(&pm) - phase_month(&po) + 6.0).rem_euclid(12.0)) - 6.0
        );
        if let (Some(score), Kind::Land) = (&score, r.kind.unwrap_or(Kind::Land)) {
            let (mut agree, mut agree_full, mut total) = (0.0, 0.0, 0.0);
            let mut model_counts: BTreeMap<&str, f64> = BTreeMap::new();
            let mut ref_counts: BTreeMap<&str, f64> = BTreeMap::new();
            for &i in &cells {
                let (Some(m), Some(o)) = (score.classes[i], ref_classes[i]) else {
                    continue;
                };
                total += c.area[i];
                if m.main() == o.main() {
                    agree += c.area[i];
                }
                if m == o {
                    agree_full += c.area[i];
                }
                *model_counts.entry(m.code()).or_default() += c.area[i];
                *ref_counts.entry(o.code()).or_default() += c.area[i];
            }
            if total > 0.0 {
                let top = |counts: &BTreeMap<&str, f64>| {
                    let mut v: Vec<_> = counts.iter().collect();
                    v.sort_by(|a, b| b.1.total_cmp(a.1));
                    v.iter()
                        .take(4)
                        .map(|(k, a)| format!("{k} {:.0}%", 100.0 * **a / total))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                line += &format!(
                    ", Köppen main {:.0}% full {:.0}%, model {} | observed {}",
                    100.0 * agree / total,
                    100.0 * agree_full / total,
                    top(&model_counts),
                    top(&ref_counts)
                );
            }
        }
        out.push(line);
    }
    Ok(out.join("\n"))
}
