//! The reference files, the checks, and the Köppen score on a made-up
//! reference.

use isotherm_fields::{Field, Output};
use isotherm_sim::Grid;
use isotherm_sim::observations::{
    Check, Goal, Kind, REGIONS, Reference, ReferenceField, RunMeans, SOIL_FIELD_CAPACITY, checks,
    diagnose, diagnose_report, koppen, koppen_report, report, speeds, speeds_report, speeds_tsv,
    write_cells, write_grid,
};

const N: usize = 16;

/// The made-up observations: a value for each cell and month, or NaN.
type Values = fn(lat: f64, lon: f64, m: usize, kind: Kind) -> f64;

fn kind_of(lat: f64, lon: f64) -> Kind {
    if lat < -80.0 {
        Kind::Neither
    } else if ((-20.0..=60.0).contains(&lon) && lat.abs() < 20.0)
        || REGIONS.iter().any(|r| r.2.contains(lat, lon))
    {
        Kind::Land
    } else {
        Kind::Sea
    }
}

fn season(m: usize) -> f64 {
    // 1 in July, −1 in January.
    -(std::f64::consts::TAU * m as f64 / 12.0).cos()
}

fn temperature(lat: f64, _: f64, m: usize, _: Kind) -> f64 {
    27.0 - 0.45 * lat.abs() + 12.0 * lat.to_radians().sin() * season(m)
}

/// The tropical rain peak is at 6° times the season, plus `shift`.
fn precipitation_shifted(lat: f64, lon: f64, m: usize, shift: f64) -> f64 {
    let peak = 6.0 * season(m) + shift;
    1.0 + 0.5 * (lon.to_radians().sin() + 1.0) + 8.0 * (-((lat - peak) / 10.0).powi(2)).exp()
}

fn pressure_shifted(lat: f64, high: f64) -> f64 {
    1005.0 + 15.0 * (-((lat.abs() - high) / 10.0).powi(2)).exp()
}

fn wind_east_shifted(lat: f64, edge: f64) -> f64 {
    6.0 * ((lat.abs() - edge) / 8.0).tanh()
}

const FIELDS: [(&str, &str, usize, f64, f64, Values); 13] = [
    ("temperature", "degC", 12, 0.01, 0.0, |lat, lon, m, k| {
        if k == Kind::Neither {
            f64::NAN
        } else {
            temperature(lat, lon, m, k)
        }
    }),
    (
        "precipitation",
        "mm/day",
        12,
        0.01,
        0.0,
        |lat, lon, m, k| {
            if k == Kind::Neither {
                f64::NAN
            } else {
                precipitation_shifted(lat, lon, m, 0.0)
            }
        },
    ),
    ("pressure", "hPa", 12, 0.1, 1000.0, |lat, _, _, _| {
        pressure_shifted(lat, 30.0)
    }),
    ("wind_east", "m/s", 12, 0.01, 0.0, |lat, _, _, _| {
        wind_east_shifted(lat, 30.0)
    }),
    ("wind_north", "m/s", 12, 0.01, 0.0, |_, lon, m, _| {
        lon.to_radians().sin() * (1.0 + 0.2 * season(m))
    }),
    ("cloud_cover", "1", 12, 0.001, 0.0, |lat, _, m, _| {
        0.5 + 0.2 * lat.to_radians().cos() + 0.05 * season(m)
    }),
    (
        "sea_surface_temperature",
        "degC",
        12,
        0.01,
        0.0,
        |lat, lon, m, k| {
            if k == Kind::Sea {
                temperature(lat, lon, m, k).max(-1.8)
            } else {
                f64::NAN
            }
        },
    ),
    // Made from the humidity and the pressure of the run below.
    ("dew_point", "degC", 12, 0.01, 0.0, |lat, _, m, _| {
        isotherm_sim::derived::dew_point_c(humidity(lat, m), pressure_shifted(lat, 30.0) * 100.0)
    }),
    ("snowfall", "mm/day", 12, 0.002, 0.0, |lat, lon, m, k| {
        (-temperature(lat, lon, m, k)).max(0.0) * 0.05
    }),
    ("soil_water", "m3/m3", 12, 0.0005, 0.0, |lat, _, m, k| {
        if k == Kind::Land {
            0.2 + 0.05 * season(m) * lat.signum()
        } else {
            f64::NAN
        }
    }),
    ("runoff", "mm/day", 12, 0.01, 0.0, |_, lon, _, k| {
        if k == Kind::Land {
            1.0 + 0.5 * lon.to_radians().cos()
        } else {
            f64::NAN
        }
    }),
    ("current_east", "m/s", 1, 0.001, 0.0, |lat, lon, _, k| {
        if k == Kind::Sea {
            0.1 * (3.0 * lat.to_radians()).sin() + 0.05 * lon.to_radians().cos()
        } else {
            f64::NAN
        }
    }),
    ("current_north", "m/s", 1, 0.001, 0.0, |lat, lon, _, k| {
        if k == Kind::Sea {
            0.08 * (2.0 * lon.to_radians()).sin() * lat.to_radians().cos()
        } else {
            f64::NAN
        }
    }),
];

fn humidity(lat: f64, m: usize) -> f64 {
    12.0 * lat.to_radians().cos() + 2.0 * season(m) * lat.to_radians().sin()
}

fn lat_lon(grid: &Grid) -> Vec<(f64, f64)> {
    (0..grid.len())
        .map(|i| {
            let (a, b) = grid.lat_lon(i);
            (a.to_degrees(), b.to_degrees())
        })
        .collect()
}

/// The made-up reference, after a trip through the file format.
fn reference() -> Reference {
    let grid = Grid::new(N);
    let cells = lat_lon(&grid);
    let kind: Vec<Kind> = cells.iter().map(|&(a, b)| kind_of(a, b)).collect();
    let fields = FIELDS
        .iter()
        .map(|&(key, unit, periods, scale, offset, f)| ReferenceField {
            key: key.to_owned(),
            unit: unit.to_owned(),
            scale,
            offset,
            planes: (0..periods)
                .map(|m| {
                    cells
                        .iter()
                        .zip(&kind)
                        .map(|(&(a, b), &k)| f(a, b, m, k) as f32)
                        .collect()
                })
                .collect(),
        })
        .collect();
    let mut reference = Reference {
        face_size: N,
        comments: vec!["# Made-up values.".to_owned()],
        global_mean_c: 14.5,
        ice_extent_km2: [[1e6; 12], [2e6; 12]],
        centers: cells,
        kind,
        beck_majority: Vec::new(),
        fields,
        points: Vec::new(),
    };
    reference.beck_majority = reference.classes();
    Reference::decode(&reference.encode()).unwrap()
}

fn field_of(planes: impl Fn(usize) -> Vec<f32>) -> Field {
    let mut field = Field::new(N);
    for m in 0..12 {
        field.months[m] = planes(m);
    }
    field.filled = [true; 12];
    field.update_year();
    field
}

/// A run that gives each output from its function of latitude, longitude,
/// and month.
fn run_fields(
    reference: &Reference,
    f: impl Fn(Output, usize, usize) -> f64,
) -> Vec<(Output, Field)> {
    [
        Output::Temperature,
        Output::IceCover,
        Output::Pressure,
        Output::WindEast,
        Output::WindNorth,
        Output::CurrentEast,
        Output::CurrentNorth,
        Output::SeaSurfaceTemperature,
        Output::Humidity,
        Output::CloudCover,
        Output::Precipitation,
        Output::Snowfall,
        Output::SoilWater,
        Output::Runoff,
    ]
    .into_iter()
    .map(|o| {
        let field = field_of(|m| {
            (0..reference.kind.len())
                .map(|i| {
                    let v = f(o, i, m);
                    if v.is_nan() { 0.0 } else { v as f32 }
                })
                .collect()
        });
        (o, field)
    })
    .collect()
}

/// The run that equals the observations.
fn observed(reference: &Reference, o: Output, i: usize, m: usize) -> f64 {
    let plane = |key: &str| {
        let f = reference.field(key).unwrap();
        f64::from(f.planes[m.min(f.planes.len() - 1)][i])
    };
    match o {
        Output::Temperature => plane("temperature"),
        Output::IceCover => 0.0,
        Output::Pressure => plane("pressure"),
        Output::WindEast => plane("wind_east"),
        Output::WindNorth => plane("wind_north"),
        Output::CurrentEast => plane("current_east"),
        Output::CurrentNorth => plane("current_north"),
        Output::SeaSurfaceTemperature => plane("sea_surface_temperature"),
        Output::Humidity => {
            let (lat, _) = reference.centers[i];
            humidity(lat, m)
        }
        Output::CloudCover => plane("cloud_cover"),
        Output::Precipitation => plane("precipitation"),
        Output::Snowfall => plane("snowfall"),
        Output::SoilWater => plane("soil_water") * 150.0 / SOIL_FIELD_CAPACITY,
        Output::Runoff => plane("runoff"),
        Output::Vegetation => 0.0,
    }
}

/// Calls `f` with the run of `fields`.
fn with_run<T>(
    reference: &Reference,
    fields: &[(Output, Field)],
    f: impl FnOnce(&RunMeans) -> T,
) -> T {
    let grid = Grid::new(N);
    let land: Vec<bool> = reference.kind.iter().map(|&k| k == Kind::Land).collect();
    let height = vec![100.0; grid.len()];
    let run = RunMeans {
        grid: &grid,
        land: &land,
        height_m: &height,
        fields: fields.iter().map(|(o, f)| (*o, f)).collect(),
        radius_m: 6.371e6,
        fine: None,
        finished: None,
    };
    f(&run)
}

fn score(
    reference: &Reference,
    fields: &[(Output, Field)],
) -> (Vec<Check>, isotherm_sim::observations::KoppenScore) {
    with_run(reference, fields, |run| {
        let checks = checks(run, reference).unwrap();
        let koppen = koppen(run, reference).unwrap();
        eprintln!("{}\n{}", report(&checks, &[]), koppen_report(&koppen));
        (checks, koppen)
    })
}

fn value(checks: &[Check], key: &str) -> f64 {
    checks
        .iter()
        .find(|c| c.key == key)
        .unwrap_or_else(|| panic!("no check {key}"))
        .value
        .unwrap_or_else(|| panic!("{key} has no value"))
}

#[test]
fn a_reference_reads_back_what_it_wrote() {
    let reference = reference();
    let again = Reference::decode(&reference.encode()).unwrap();
    assert_eq!(again.face_size, N);
    assert_eq!(again.comments, reference.comments);
    assert_eq!(again.kind, reference.kind);
    assert_eq!(again.beck_majority, reference.beck_majority);
    assert_eq!(again.ice_extent_km2, reference.ice_extent_km2);
    assert_eq!(again.fields.len(), FIELDS.len());
    for (a, b) in again.fields.iter().zip(&reference.fields) {
        assert_eq!(
            (&a.key, &a.unit, a.scale, a.offset),
            (&b.key, &b.unit, b.scale, b.offset)
        );
        for (pa, pb) in a.planes.iter().zip(&b.planes) {
            assert!(
                pa.iter().zip(pb).all(|(x, y)| x.to_bits() == y.to_bits()),
                "{}",
                a.key
            );
        }
    }
    // The planes keep the missing values and round to the scale.
    let t = reference.field("temperature").unwrap();
    assert!(t.planes[0].iter().any(|v| v.is_nan()));
    let grid = Grid::new(N);
    let i = (0..grid.len())
        .find(|&i| reference.kind[i] == Kind::Land)
        .unwrap();
    let (lat, lon) = reference.centers[i];
    let exact = temperature(lat, lon, 3, Kind::Land);
    assert!((f64::from(t.planes[3][i]) - exact).abs() <= 0.005 + 1e-4);
    assert!(Reference::decode(b"ISOREF02").is_err());
    let mut cut = reference.encode();
    cut.truncate(cut.len() - 10);
    assert!(Reference::decode(&cut).is_err());
}

#[test]
fn a_missing_reference_file_names_the_script() {
    let error = Reference::earth(48).unwrap_err();
    assert_eq!(
        error,
        "No reference values for a grid of 48. Run scripts/isotherm-data/observations.sh 48."
    );
}

#[test]
fn the_reference_classes_are_the_classes_of_the_land_cells() {
    let reference = reference();
    let classes = reference.classes();
    for (i, class) in classes.iter().enumerate() {
        assert_eq!(class.is_some(), reference.kind[i] == Kind::Land, "{i}");
    }
    // A wet cell at the equator is tropical.
    let i = (0..classes.len())
        .filter(|&i| reference.kind[i] == Kind::Land)
        .min_by(|&a, &b| {
            reference.centers[a]
                .0
                .abs()
                .total_cmp(&reference.centers[b].0.abs())
        })
        .unwrap();
    let main = classes[i].unwrap().main();
    assert_eq!(main, isotherm_classify::MainClass::A, "{:?}", classes[i]);
}

#[test]
fn a_run_that_equals_the_observations_scores_perfectly() {
    let reference = reference();
    let fields = run_fields(&reference, |o, i, m| observed(&reference, o, i, m));
    let (checks, koppen) = score(&reference, &fields);
    for c in &checks {
        if c.key.starts_with("ice_") || c.key == "global_mean" {
            continue;
        }
        let Some(v) = c.value else {
            // The made-up world has no land in some regions.
            if c.key.starts_with("region_") {
                continue;
            }
            panic!("{} has no value: {}", c.key, c.note);
        };
        // A regional check in percent is an error, and the other checks in
        // percent are agreements.
        let expected = if c.unit == "%" && !c.key.starts_with("region_") {
            100.0
        } else if c.key.contains("pattern")
            || c.key.starts_with("wbc_")
            || c.key == "region_plains_gradient_sign"
            || c.key == "precip_dry_land"
        {
            1.0
        } else {
            0.0
        };
        // The dew point of the run uses the pressure after the rounding of
        // the file.
        let tolerance = if c.key.starts_with("dew_point") {
            0.01
        } else {
            1e-4
        };
        assert!((v - expected).abs() < tolerance, "{}: {v}", c.key);
    }
    for c in &koppen.checks {
        assert_eq!(c.value, Some(100.0), "{}", c.key);
    }
    assert!(koppen.reference.weight > 0.0);
}

#[test]
fn a_shifted_run_shows_each_shift() {
    let reference = reference();
    let fields = run_fields(&reference, |o, i, m| {
        let ((lat, lon), k) = (reference.centers[i], reference.kind[i]);
        let obs = observed(&reference, o, i, m);
        match o {
            Output::Temperature => obs + 2.0,
            Output::Precipitation if k != Kind::Neither => {
                precipitation_shifted(lat, lon, m, 6.0) + 1.0
            }
            Output::Pressure => pressure_shifted(lat, 36.0),
            Output::WindEast => wind_east_shifted(lat, 36.0),
            Output::WindNorth => -obs,
            Output::CloudCover => obs + 0.1,
            Output::SeaSurfaceTemperature => obs - 1.0,
            Output::CurrentEast | Output::CurrentNorth => 2.0 * obs,
            Output::Runoff => obs + 0.5,
            _ => obs,
        }
    });
    let (checks, _) = score(&reference, &fields);
    let near = |key: &str, expected: f64, tolerance: f64| {
        let v = value(&checks, key);
        assert!(
            (v - expected).abs() <= tolerance,
            "{key}: {v}, not {expected}"
        );
    };
    for key in ["land_cells", "land_cells_month", "sea_cells"] {
        near(key, 2.0, 1e-3);
    }
    near("land_range", 0.0, 1e-3);
    near("cloud_land_cells", 0.1, 1e-3);
    near("sst_year", 1.0, 1e-3);
    near("sst_cells", 1.0, 1e-3);
    near("runoff_cells", 0.5, 1e-3);
    near("precip_peak_jan", 6.0, 2.0);
    near("precip_peak_jul", 6.0, 2.0);
    near("pressure_high_north", 6.0, 2.0);
    near("pressure_high_south", 6.0, 2.0);
    near("wind_sign_north", 6.0, 2.0);
    near("wind_sign_south", 6.0, 2.0);
    let wind = value(&checks, "wind_pattern");
    assert!(wind > 0.0 && wind < 0.99, "{wind}");
    // Twice the current has the same shape.
    near("current_pattern", 1.0, 1e-4);
    for (key, ..) in isotherm_sim::observations::BASINS {
        if let Some(c) = checks.iter().find(|c| c.key == key && c.value.is_some()) {
            near(c.key, 1.0, 1e-4);
        }
    }
    assert!(value(&checks, "current_cells") > 0.01);
    // The precipitation is 1 mm/day higher plus the shift of its peak.
    assert!(value(&checks, "precip_land_cells") > 1.0);
    for (key, ..) in REGIONS {
        assert!(value(&checks, key) > 0.5, "{key}");
    }
    assert!(value(&checks, "precip_land_pattern") < 1.0);
}

#[test]
fn the_goals_of_the_new_checks_follow_the_design() {
    let reference = reference();
    let fields = run_fields(&reference, |o, i, m| observed(&reference, o, i, m));
    let (checks, koppen) = score(&reference, &fields);
    let goal = |key: &str| {
        checks
            .iter()
            .chain(&koppen.checks)
            .find(|c| c.key == key)
            .unwrap()
            .goal
    };
    assert_eq!(goal("precip_peak_jul"), Goal::AtMost(5.0));
    assert_eq!(goal("precip_land_pattern"), Goal::AtLeast(0.6));
    assert_eq!(goal("precip_land_season"), Goal::AtLeast(70.0));
    assert_eq!(goal("wind_pattern"), Goal::AtLeast(0.7));
    for key in [
        "land_zonal",
        "sea_zonal",
        "precip_land_zonal",
        "precip_sea_zonal",
        "cloud_zonal",
    ] {
        assert!(checks.iter().all(|c| c.key != key), "{key}");
    }
    assert_eq!(goal("sst_year"), Goal::AtMost(2.5));
    assert_eq!(goal("current_pattern"), Goal::AtLeast(0.5));
    assert_eq!(goal("wbc_north_atlantic"), Goal::AtMost(2.0));
    assert_eq!(goal("koppen_main"), Goal::AtLeast(70.0));
    assert_eq!(
        goal("koppen_full"),
        Goal::NoWorse {
            higher_better: true
        }
    );
}

/// The first land cell of the made-up reference in the Sahara.
fn sahara_cell(reference: &Reference) -> usize {
    (0..reference.kind.len())
        .find(|&i| {
            let (lat, lon) = reference.centers[i];
            reference.kind[i] == Kind::Land && REGIONS[0].2.contains(lat, lon)
        })
        .unwrap()
}

#[test]
fn the_diagnosis_shows_a_seasonal_bias_in_each_region() {
    let reference = reference();
    let hot = sahara_cell(&reference);
    let season = |m: usize| -(std::f64::consts::TAU * m as f64 / 12.0).cos();
    let fields = run_fields(&reference, |o, i, m| {
        let obs = observed(&reference, o, i, m);
        match o {
            Output::Temperature if i == hot => obs + 12.0,
            Output::Temperature => obs + 2.0 + season(m),
            _ => obs,
        }
    });
    let outputs = with_run(&reference, &fields, |run| {
        diagnose(run, &reference).unwrap()
    });
    eprintln!("{}", diagnose_report(&outputs));
    let t = outputs.iter().find(|d| d.key == "temperature").unwrap();
    assert!(t.note.is_none());
    let djf = 2.0 + (season(11) + season(0) + season(1)) / 3.0;
    for r in t.regions.iter().filter(|r| r.region != "Sahara") {
        assert!(r.cells > 0);
        assert!((r.djf[0] - djf).abs() < 1e-3, "{}: {:?}", r.region, r.djf);
        assert!((r.jja[0] - (4.0 - djf)).abs() < 1e-3, "{}", r.region);
        assert!((r.year[0] - 2.0).abs() < 1e-3, "{}", r.region);
        assert!(
            (r.rms - 4.5_f64.sqrt()).abs() < 1e-3,
            "{}: {}",
            r.region,
            r.rms
        );
    }
    assert!(t.regions.iter().any(|r| r.region == "Sahara"));
    assert!(t.regions.iter().any(|r| r.region == "North Atlantic"));
    // The hot cell comes first, then cells with the same error.
    assert_eq!(t.worst[0].index, hot);
    assert!((t.worst[0].rms - 12.0).abs() < 1e-3);
    assert!((t.worst[1].rms - 4.5_f64.sqrt()).abs() < 1e-3);
    assert_eq!(t.worst.len(), 10);
    // A vector output has two components, and the current is yearly.
    let current = outputs.iter().find(|d| d.key == "current").unwrap();
    assert!(current.vector && !current.monthly);
    assert!(
        current
            .regions
            .iter()
            .all(|r| r.djf[0].is_nan() && r.year.len() == 2)
    );
}

#[test]
fn the_files_of_the_cells_hold_each_compared_cell() {
    let reference = reference();
    let fields = run_fields(&reference, |o, i, m| observed(&reference, o, i, m));
    let dir = std::env::temp_dir().join(format!("isotherm-checks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let written = with_run(&reference, &fields, |run| {
        let mut w = write_cells(&dir, run, &reference).unwrap();
        w.extend(write_grid(&dir, run, &reference).unwrap());
        w
    });
    assert!(written.iter().all(|p| p.exists()));
    let text = std::fs::read_to_string(dir.join("compare-temperature.tsv")).unwrap();
    let mut lines = text.lines();
    let head: Vec<&str> = lines.next().unwrap().split('\t').collect();
    assert_eq!(
        head[..6],
        ["cell", "lat", "lon", "kind", "height_m", "model_jan"]
    );
    assert_eq!(head.len(), 5 + 24);
    assert_eq!(*head.last().unwrap(), "obs_dec");
    let i = sahara_cell(&reference);
    let row = lines
        .find(|l| l.starts_with(&format!("{i}\t")))
        .unwrap()
        .split('\t')
        .collect::<Vec<_>>();
    assert_eq!(row.len(), head.len());
    assert_eq!(row[3], "land");
    assert_eq!(row[4], "100.000");
    assert_eq!(row[5], row[17], "the model equals the observation");
    let current = std::fs::read_to_string(dir.join("compare-current.tsv")).unwrap();
    assert!(current.starts_with(
        "cell\tlat\tlon\tkind\theight_m\tmodel_east_year\tmodel_north_year\tobs_east_year\tobs_north_year\n"
    ));
    let model = std::fs::read_to_string(dir.join("model-temperature.tsv")).unwrap();
    assert_eq!(model.lines().count(), 1 + reference.kind.len());
    assert!(dir.join("classes.tsv").exists());
    assert!(dir.join("reference-cells.tsv").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A run with a wind of 3 m/s east in each cell and a current of 0.5 m/s
/// north in the sea cells, on a reference with a wind of 4 m/s east and a
/// current of 0.25 m/s north.
#[test]
fn the_speeds_are_by_class_and_band() {
    let mut reference = reference();
    for f in &mut reference.fields {
        let value = match f.key.as_str() {
            "wind_east" => 4.0,
            "current_north" => 0.25,
            "wind_north" | "current_east" => 0.0,
            _ => continue,
        };
        for p in &mut f.planes {
            p.fill(value);
        }
    }
    let fields = run_fields(&reference, |o, _, _| match o {
        Output::WindEast => 3.0,
        Output::CurrentNorth => 0.5,
        _ => 0.0,
    });
    let rows = with_run(&reference, &fields, |run| speeds(run, &reference).unwrap());
    let table = speeds_report(&rows);
    eprintln!("{table}");
    assert_eq!(rows.len(), 12);
    let grid = Grid::new(N);
    let land: Vec<bool> = reference.kind.iter().map(|&k| k == Kind::Land).collect();
    let near = |i: usize| {
        grid.edges(i)
            .iter()
            .any(|e| land[e.neighbor as usize] != land[i])
    };
    for r in &rows {
        let count = (0..grid.len())
            .filter(|&i| {
                let lat = reference.centers[i].0.abs();
                let in_band =
                    lat >= r.band.0 && (lat < r.band.1 || (r.band.1 == 60.0 && lat <= 60.0));
                let class = match (land[i], near(i)) {
                    (false, true) => "sea near land",
                    (true, true) => "land near sea",
                    (false, false) => "open sea",
                    (true, false) => "inland",
                };
                in_band && class == r.class
            })
            .count();
        assert_eq!(r.wind_cells, count, "{} {:?}", r.class, r.band);
        let sea = r.class.contains("sea") && !r.class.starts_with("land");
        assert_eq!(r.current_cells, if sea { count } else { 0 });
        if count > 0 {
            assert!((r.wind_model - 3.0).abs() < 1e-6 && (r.wind_obs - 4.0).abs() < 1e-6);
            assert!((r.wind_max - 3.0).abs() < 1e-6);
        }
        if sea && count > 0 {
            assert!((r.current_model - 0.5).abs() < 1e-6);
            assert!((r.current_obs - 0.25).abs() < 1e-6);
            assert!((r.current_max - 0.5).abs() < 1e-6);
        } else {
            assert!(r.current_model.is_nan());
        }
    }
    assert!(
        rows.iter()
            .any(|r| r.class == "sea near land" && r.wind_cells > 0)
    );
    assert!(rows.iter().any(|r| r.class == "inland" && r.wind_cells > 0));
    let tsv = speeds_tsv(&rows);
    assert_eq!(tsv.lines().count(), 13);
    assert!(tsv.starts_with("class\tlat_min\tlat_max\twind_cells"));
}

#[test]
fn dry_land_on_one_side_only_fails_the_dry_land_check_with_a_value() {
    // The made-up world has no dry land, and the run has no rain.
    let reference = reference();
    let fields = run_fields(&reference, |o, i, m| {
        let obs = observed(&reference, o, i, m);
        match o {
            Output::Precipitation => 0.0,
            _ => obs,
        }
    });
    let (checks, _) = score(&reference, &fields);
    let c = checks.iter().find(|c| c.key == "precip_dry_land").unwrap();
    let v = c.value.expect("a value");
    assert!(v > 2.0 && v.is_finite(), "{v}");
    assert!(!c.passes());
    assert_eq!(c.note, "model 100.00 %, observed 0.00 %");
}
