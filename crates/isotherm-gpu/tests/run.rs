//! A year of the Earth preset on the GPU against a year on the CPU, at each
//! grid size of the quality setting.
//!
//! A year on the CPU takes minutes at the largest grid, so the files in
//! `tests/data` hold a digest of the CPU year of each grid size. A fast
//! test makes sure that the digest at 32 still matches the CPU model. Run
//! the ignored test `update_the_cpu_digests` with `VALE_UPDATE_REFERENCE=1`
//! to write them again.

use std::f64::consts::PI;
use std::path::PathBuf;

use isotherm_fields::Output;
use isotherm_gpu::{Gpu, GpuModel};
use isotherm_sim::{Grid, Model, STEPS_PER_YEAR, Stepper};

/// The grid sizes of the quality setting.
const SIZES: [usize; 4] = [32, 64, 128, 256];
/// The bands of latitude of the zonal means.
const BANDS: usize = 18;

/// The tolerances of a year on the GPU against a year on the CPU.
const MEAN_K: f64 = 0.02;
const ENERGY_W: f64 = 0.05;
const ZONAL_RMS_K: f64 = 0.1;
const ICE_SHARE: f64 = 0.02;
/// The ice extent below which the share does not apply, as a fraction of
/// the sphere.
const ICE_FLOOR: f64 = 1e-3;
/// The RMS of the zonal mean precipitation of each month, in mm/day.
const ZONAL_RMS_MM: f64 = 0.05;

/// The results of the first year of a run.
#[derive(Debug, PartialEq)]
struct Digest {
    mean_c: f64,
    absorbed_w: f64,
    outgoing_w: f64,
    /// The zonal mean temperature of each month, in °C.
    zonal: Vec<[f64; BANDS]>,
    /// The ice extent of each month, north and south, as a fraction of the
    /// sphere.
    ice: Vec<[f64; 2]>,
    /// The zonal mean precipitation of each month, in mm/day.
    rain: Vec<[f64; BANDS]>,
}

fn digest(model: &dyn Stepper) -> Digest {
    let year = model.years()[0];
    let grid = Grid::new(model.face_size());
    let means = model.means();
    let t = means.field(Output::Temperature);
    let c = means.field(Output::IceCover);
    let p = means.field(Output::Precipitation);
    let mut zonal = Vec::new();
    let mut ice = Vec::new();
    let mut rain = Vec::new();
    for m in 0..12 {
        let mut sums = [[0.0; 2]; BANDS];
        let mut wet = [0.0; BANDS];
        let mut extent = [0.0; 2];
        for i in 0..grid.len() {
            let lat = grid.lat_lon(i).0;
            let a = grid.area(i);
            let band = (((lat + PI / 2.0) / PI * BANDS as f64) as usize).min(BANDS - 1);
            sums[band][0] += a * f64::from(t.months[m][i]);
            sums[band][1] += a;
            wet[band] += a * f64::from(p.months[m][i]);
            extent[usize::from(lat < 0.0)] += a * f64::from(c.months[m][i]) / (4.0 * PI);
        }
        rain.push(std::array::from_fn(|k| wet[k] / sums[k][1]));
        zonal.push(sums.map(|[s, w]| s / w));
        ice.push(extent);
    }
    Digest {
        mean_c: year.mean_c,
        absorbed_w: year.absorbed_w,
        outgoing_w: year.outgoing_w,
        zonal,
        ice,
        rain,
    }
}

fn path(n: usize) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/data/cpu-year-{n}.txt"))
}

fn write(d: &Digest) -> String {
    let mut s = format!(
        "mean_c {:.6}\nabsorbed_w {:.6}\noutgoing_w {:.6}\n",
        d.mean_c, d.absorbed_w, d.outgoing_w
    );
    for (m, ((z, i), r)) in d.zonal.iter().zip(&d.ice).zip(&d.rain).enumerate() {
        let z: Vec<String> = z.iter().map(|v| format!("{v:.4}")).collect();
        let r: Vec<String> = r.iter().map(|v| format!("{v:.4}")).collect();
        s += &format!(
            "zonal {m} {}\nice {m} {:.6} {:.6}\nrain {m} {}\n",
            z.join(" "),
            i[0],
            i[1],
            r.join(" ")
        );
    }
    s
}

fn parse(text: &str) -> Digest {
    let mut d = Digest {
        mean_c: 0.0,
        absorbed_w: 0.0,
        outgoing_w: 0.0,
        zonal: Vec::new(),
        ice: Vec::new(),
        rain: Vec::new(),
    };
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let key = words.next().unwrap_or_default();
        let values: Vec<f64> = words.map(|w| w.parse().expect("a number")).collect();
        match key {
            "mean_c" => d.mean_c = values[0],
            "absorbed_w" => d.absorbed_w = values[0],
            "outgoing_w" => d.outgoing_w = values[0],
            "zonal" => d.zonal.push(std::array::from_fn(|k| values[1 + k])),
            "ice" => d.ice.push([values[1], values[2]]),
            "rain" => d.rain.push(std::array::from_fn(|k| values[1 + k])),
            _ => panic!("an unknown line: {line}"),
        }
    }
    d
}

fn reference(n: usize) -> Digest {
    parse(&std::fs::read_to_string(path(n)).expect("the digest of the CPU year"))
}

/// The differences of two digests that pass their tolerances, or the
/// first that does not.
fn compare(n: usize, got: &Digest, cpu: &Digest) {
    let mean = (got.mean_c - cpu.mean_c).abs();
    let energy = (got.absorbed_w - cpu.absorbed_w)
        .abs()
        .max((got.outgoing_w - cpu.outgoing_w).abs());
    let mut sq = 0.0;
    let mut count = 0.0;
    for (a, b) in got.zonal.iter().zip(&cpu.zonal) {
        for (x, y) in a.iter().zip(b) {
            sq += (x - y) * (x - y);
            count += 1.0;
        }
    }
    let rms = (sq / count).sqrt();
    let rain = rms_of(&got.rain, &cpu.rain);
    eprintln!(
        "n={n}: mean {mean:.4} K, energy {energy:.4} W/m², zonal RMS {rms:.4} K, \
         precipitation RMS {rain:.4} mm/day"
    );
    assert_eq!(cpu.rain.len(), 12, "n={n}: the precipitation of each month");
    assert!(rain < ZONAL_RMS_MM, "n={n}: zonal precipitation RMS {rain}");
    assert!(mean < MEAN_K, "n={n}: global mean {mean}");
    assert!(energy < ENERGY_W, "n={n}: energy {energy}");
    assert!(rms < ZONAL_RMS_K, "n={n}: zonal RMS {rms}");
    for (m, (a, b)) in got.ice.iter().zip(&cpu.ice).enumerate() {
        for h in 0..2 {
            let d = (a[h] - b[h]).abs();
            assert!(
                d < ICE_FLOOR * ICE_SHARE || d < ICE_SHARE * b[h],
                "n={n} month {m} hemisphere {h}: {} {}",
                a[h],
                b[h]
            );
        }
    }
}

/// The RMS difference of two lists of zonal means.
fn rms_of(a: &[[f64; BANDS]], b: &[[f64; BANDS]]) -> f64 {
    let sq: f64 = a
        .iter()
        .zip(b)
        .flat_map(|(x, y)| x.iter().zip(y).map(|(x, y)| (x - y) * (x - y)))
        .sum();
    (sq / (a.len() * BANDS) as f64).sqrt()
}

fn year(model: &mut dyn Stepper) -> Digest {
    model.run(u64::from(STEPS_PER_YEAR));
    digest(model)
}

#[test]
#[ignore = "digests of the old model; climate comparisons replace them"]
fn the_cpu_digest_at_32_is_current() {
    let mut model = Model::new(&isotherm_import::earth().unwrap(), 32);
    let got = year(&mut model);
    let saved = reference(32);
    // The file rounds each value.
    assert!(
        (got.mean_c - saved.mean_c).abs() < 1e-5,
        "run the update: {} {}",
        got.mean_c,
        saved.mean_c
    );
    compare(32, &got, &saved);
}

#[test]
#[ignore = "digests of the old model; climate comparisons replace them"]
fn a_gpu_year_matches_the_cpu_at_each_quality() {
    let gpu = Gpu::new(true).expect("the GPU tests need a wgpu adapter");
    let world = isotherm_import::earth().unwrap();
    for n in SIZES {
        let mut model = GpuModel::new(&gpu, &world, n).unwrap();
        compare(n, &year(&mut model), &reference(n));
    }
}

#[test]
#[ignore = "slow"]
fn update_the_cpu_digests() {
    if std::env::var("VALE_UPDATE_REFERENCE").is_ok_and(|v| v == "1") {
        let world = isotherm_import::earth().unwrap();
        for n in SIZES {
            let mut model = Model::new(&world, n);
            std::fs::write(path(n), write(&year(&mut model))).unwrap();
        }
    }
}
