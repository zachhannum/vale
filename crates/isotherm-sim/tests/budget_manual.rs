//! The energy budget of the northeast Atlantic and the northward heat
//! transport of the Atlantic ocean in the Earth preset. Run it with
//! `cargo test --release -p isotherm-sim --test budget_manual -- --ignored --nocapture`.
//! `ISOTHERM_SIZES` gives the face size, `ISOTHERM_YEARS` the most years
//! before the year of the budget, and `ISOTHERM_OVERTURNING_SV` the
//! overturning of each hemisphere, in Sv.

use isotherm_sim::budget::Term;
use isotherm_sim::grid::Grid;
use isotherm_sim::{Model, Params, STEPS_PER_YEAR};

const TERMS: [(Term, &str); 7] = [
    (Term::Absorbed, "light"),
    (Term::Outgoing, "infrared"),
    (Term::Air, "air"),
    (Term::OceanDiffusion, "diffusion"),
    (Term::OceanAdvection, "gyres"),
    (Term::Overturning, "overturn"),
    (Term::Storage, "storage"),
];

fn lat_lon(grid: &Grid, i: usize) -> (f64, f64) {
    let c = grid.center(i);
    (c[2].asin().to_degrees(), c[1].atan2(c[0]).to_degrees())
}

/// True for a sea cell of the Atlantic or the Arctic Ocean.
fn atlantic(lat: f64, lon: f64) -> bool {
    lat > 66.0
        || (lat > -35.0 && (-100.0..25.0).contains(&lon) && !(lat < 9.0 && lon < -80.0))
        || (lat > 48.0 && (-100.0..45.0).contains(&lon))
}

#[test]
#[ignore = "manual"]
fn manual_northeast_atlantic_budget() {
    let n: usize = std::env::var("ISOTHERM_SIZES")
        .map(|s| s.parse().unwrap())
        .unwrap_or(64);
    let years: u64 = std::env::var("ISOTHERM_YEARS")
        .map(|s| s.parse().unwrap())
        .unwrap_or(30);
    let mut params = Params::earth();
    if let Ok(sv) = std::env::var("ISOTHERM_OVERTURNING_SV") {
        params.overturning_m3_s = sv.parse::<f64>().unwrap() * 1e6;
    }
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::with_params(&world, n, params);
    // The run stops early when its climate is stable.
    model.run(years * u64::from(STEPS_PER_YEAR));
    model.track_budget();
    for _ in 0..STEPS_PER_YEAR {
        model.step();
    }
    let grid = model.grid().clone();
    let land = model.land().to_vec();
    let b = model.budget().unwrap();
    let a = model.setup().radius_m;

    let mut header = String::from("region                ");
    for (_, name) in TERMS {
        header += &format!("{name:>10}");
    }
    println!("{header}  residual   (W/m², yearly mean)");
    let regions: [(&str, [f64; 4]); 5] = [
        ("west of Scotland", [55.0, 60.0, -14.0, -5.0]),
        ("Norwegian Sea", [62.0, 72.0, -5.0, 15.0]),
        ("Barents Sea", [70.0, 80.0, 20.0, 55.0]),
        ("subpolar gyre", [50.0, 62.0, -50.0, -20.0]),
        ("Gulf Stream", [33.0, 45.0, -75.0, -50.0]),
    ];
    for (name, [s, nn, w, e]) in regions {
        let mut sums = [0.0; 7];
        let mut area = 0.0;
        for i in 0..grid.len() {
            let (lat, lon) = lat_lon(&grid, i);
            if land[i] || lat < s || lat > nn || lon < w || lon > e {
                continue;
            }
            for (k, (term, _)) in TERMS.iter().enumerate() {
                sums[k] += b.mean(i, *term) * grid.area(i);
            }
            area += grid.area(i);
        }
        let mut line = format!("{name:<22}");
        for v in sums {
            line += &format!("{:>10.1}", v / area);
        }
        let residual = sums[..6].iter().sum::<f64>() - sums[6];
        println!("{line}{:>10.1}", residual / area);
    }

    // The sinking of the overturning, in boxes of 10° of latitude and 30°
    // of longitude.
    let sink = model.circulation().overturning().sinking();
    let mut boxes = std::collections::BTreeMap::new();
    for (i, &q) in sink.iter().enumerate() {
        if q > 0.0 {
            let (lat, lon) = lat_lon(&grid, i);
            let key = (
                (lat / 10.0).floor() as i32 * 10,
                (lon / 30.0).floor() as i32 * 30,
            );
            *boxes.entry(key).or_insert(0.0) += q / 1e6;
        }
    }
    println!("\nsinking, Sv, by box of latitude and longitude:");
    for ((lat, lon), q) in boxes {
        if q > 0.1 {
            println!("  {lat:>4} {lon:>5} {q:>6.2}");
        }
    }

    // The northward heat transport of the ocean across each latitude in
    // the Atlantic: the convergence north of it.
    println!(
        "\nnorthward heat transport of the Atlantic, PW: gyres, diffusion, overturning, total"
    );
    for lat0 in [-30.0, 0.0, 26.0, 40.0, 50.0, 60.0, 66.0, 70.0] {
        let mut t = [0.0; 3];
        for i in 0..grid.len() {
            let (lat, lon) = lat_lon(&grid, i);
            if land[i] || lat < lat0 || !atlantic(lat, lon) {
                continue;
            }
            let w = grid.area(i) * a * a;
            t[0] += b.mean(i, Term::OceanAdvection) * w;
            t[1] += b.mean(i, Term::OceanDiffusion) * w;
            t[2] += b.mean(i, Term::Overturning) * w;
        }
        let pw = t.map(|v| v / 1e15);
        println!(
            "{lat0:>6.0}° {:>8.3} {:>8.3} {:>8.3} {:>8.3}",
            pw[0],
            pw[1],
            pw[2],
            pw.iter().sum::<f64>()
        );
    }
}
