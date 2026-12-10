//! The diagnostic climate: equal results, the solve of each month, the
//! score of the Earth preset, and the physical checks of other worlds.

use std::sync::OnceLock;

use isotherm_fields::{Field, Output, Period};
use isotherm_import::{Samples, to_terrain};
use isotherm_sim::diag::{Climate, Tune, climate};
use isotherm_sim::observations::{Reference, RunMeans, koppen};
use isotherm_sim::{Grid, Params, land_cells};
use isotherm_world::{Planet, World};

/// The lowest agreement of the Earth preset at grid 32 with the map of
/// Beck et al. (2023), main classes and 30 classes, in %.
const FLOOR_MAIN: f64 = 76.0;
const FLOOR_FULL: f64 = 41.0;

fn earth() -> &'static (World, Climate) {
    static EARTH: OnceLock<(World, Climate)> = OnceLock::new();
    EARTH.get_or_init(|| {
        let world = isotherm_import::earth().unwrap();
        let climate = climate(&world, 32, Params::earth(), &Tune::default());
        (world, climate)
    })
}

fn field(climate: &Climate, output: Output) -> &Field {
    &climate
        .fields
        .iter()
        .find(|(o, _)| *o == output)
        .unwrap_or_else(|| panic!("no {}", output.key()))
        .1
}

#[test]
fn equal_input_gives_equal_results() {
    let world = isotherm_import::earth().unwrap();
    let a = climate(&world, 16, Params::earth(), &Tune::default());
    let b = climate(&world, 16, Params::earth(), &Tune::default());
    assert_eq!(a.fields.len(), b.fields.len());
    for ((oa, fa), (ob, fb)) in a.fields.iter().zip(&b.fields) {
        assert_eq!(oa, ob);
        for m in 0..12 {
            let (x, y) = (fa.get(Period::Month(m)), fb.get(Period::Month(m)));
            assert!(
                x.map(|x| x.iter().map(|v| v.to_bits()).collect::<Vec<_>>())
                    == y.map(|y| y.iter().map(|v| v.to_bits()).collect::<Vec<_>>()),
                "{} differs in month {m}",
                oa.key()
            );
        }
    }
}

#[test]
fn the_water_of_each_month_settles() {
    let (_, climate) = earth();
    assert!(climate.unsettled.is_empty(), "{:?}", climate.unsettled);
}

#[test]
fn the_earth_preset_keeps_its_score_at_grid_32() {
    let (world, climate) = earth();
    let grid = Grid::new(32);
    let land = land_cells(world, &grid);
    let height = isotherm_sim::cell_heights(world, &grid);
    let run = RunMeans {
        grid: &grid,
        land: &land,
        height_m: &height,
        fields: climate.fields.iter().map(|(o, f)| (*o, f)).collect(),
        radius_m: world.planet.radius_m,
        fine: None,
        finished: None,
    };
    let score = koppen(&run, &Reference::earth(32).unwrap()).unwrap();
    let (main, full) = (100.0 * score.map.main, 100.0 * score.map.full);
    assert!(main >= FLOOR_MAIN, "main classes {main:.1} %");
    assert!(full >= FLOOR_FULL, "30 classes {full:.1} %");
}

/// The physical checks of a climate. Hot deserts by the B rule of Peel et
/// al. (2007), the rain belt, and the seasonal range of land and sea.
struct Checks {
    /// The share of the land that is hot desert, and that share poleward
    /// of 60°.
    hot_desert: f64,
    polar_hot_desert: f64,
    /// The latitude of the wettest band of 10° in January and in July.
    wettest: [f64; 2],
    /// The mean range from January to July of land and of sea from 30 to
    /// 60°, in K.
    range_land: f64,
    range_sea: f64,
}

fn checks(world: &World, climate: &Climate) -> (Checks, Grid, Vec<bool>) {
    let grid = Grid::new(climate.n);
    let land = land_cells(world, &grid);
    let month = |o, m| field(climate, o).get(Period::Month(m)).unwrap();
    let t: Vec<&[f32]> = (0..12).map(|m| month(Output::Temperature, m)).collect();
    let p: Vec<&[f32]> = (0..12).map(|m| month(Output::Precipitation, m)).collect();
    let lat: Vec<f64> = (0..grid.len())
        .map(|i| grid.lat_lon(i).0.to_degrees())
        .collect();
    let (mut land_n, mut hot, mut polar_n, mut polar_hot) = (0.0, 0.0, 0.0, 0.0);
    let (mut range_land, mut nl, mut range_sea, mut ns) = (0.0, 0.0, 0.0, 0.0);
    for i in 0..grid.len() {
        let range = f64::from((t[6][i] - t[0][i]).abs());
        if (30.0..60.0).contains(&lat[i].abs()) {
            if land[i] {
                range_land += range;
                nl += 1.0;
            } else {
                range_sea += range;
                ns += 1.0;
            }
        }
        if !land[i] {
            continue;
        }
        let mean_t = (0..12).map(|m| f64::from(t[m][i])).sum::<f64>() / 12.0;
        let mm: Vec<f64> = (0..12).map(|m| f64::from(p[m][i]) * 30.4).collect();
        let year: f64 = mm.iter().sum();
        let summer: f64 = (0..12)
            .filter(|&m| (lat[i] >= 0.0) == (3..9).contains(&m))
            .map(|m| mm[m])
            .sum();
        let threshold = if summer >= 0.7 * year {
            2.0 * mean_t + 28.0
        } else if summer <= 0.3 * year {
            2.0 * mean_t
        } else {
            2.0 * mean_t + 14.0
        };
        let desert = mean_t >= 18.0 && year < 5.0 * threshold;
        land_n += 1.0;
        hot += f64::from(u8::from(desert));
        if lat[i].abs() >= 60.0 {
            polar_n += 1.0;
            polar_hot += f64::from(u8::from(desert));
        }
    }
    let wettest = [0, 6].map(|m| {
        (-9..9)
            .map(|b| f64::from(b) * 10.0 + 5.0)
            .max_by(|&a, &b| {
                let mean = |c: f64| {
                    let v: Vec<f64> = (0..grid.len())
                        .filter(|&i| (lat[i] - c).abs() < 5.0)
                        .map(|i| f64::from(p[m][i]))
                        .collect();
                    v.iter().sum::<f64>() / v.len().max(1) as f64
                };
                mean(a).total_cmp(&mean(b))
            })
            .unwrap()
    });
    let checks = Checks {
        hot_desert: hot / land_n,
        polar_hot_desert: if polar_n > 0.0 {
            polar_hot / polar_n
        } else {
            0.0
        },
        wettest,
        range_land: range_land / nl,
        range_sea: range_sea / ns,
    };
    (checks, grid, land)
}

/// The checks that each world with an Earth-like planet passes.
fn assert_physical(checks: &Checks) {
    assert!(
        checks.hot_desert > 0.03 && checks.hot_desert < 0.4,
        "hot desert {:.3}",
        checks.hot_desert
    );
    assert_eq!(checks.polar_hot_desert, 0.0);
    // The rain belt follows the sun.
    assert!(
        checks.wettest[0] < 0.0 && checks.wettest[0] > -20.0,
        "{:?}",
        checks.wettest
    );
    assert!(
        checks.wettest[1] > 0.0 && checks.wettest[1] < 20.0,
        "{:?}",
        checks.wettest
    );
    // Land has a much larger seasonal range than the sea.
    assert!(
        checks.range_land > 3.0 * checks.range_sea,
        "{:.1} {:.1}",
        checks.range_land,
        checks.range_sea
    );
}

/// One continent from 50° W to 50° E and from 45° S to 65° N, 300 m high,
/// in a sea 4,000 m deep, on the planet of the Earth.
fn supercontinent() -> World {
    let (width, height) = (720, 360);
    let levels = (0..width * height)
        .map(|k| {
            let lon = (k % width) as f64 / width as f64 * 360.0 - 180.0 + 0.25;
            let lat = 90.0 - (k / width) as f64 / height as f64 * 180.0 - 0.25;
            if lon.abs() < 50.0 && (-45.0..65.0).contains(&lat) {
                u16::MAX
            } else {
                0
            }
        })
        .collect();
    let samples = Samples::Meters {
        width,
        height,
        levels,
        low_m: -4000.0,
        high_m: 300.0,
    };
    World {
        name: "Supercontinent".to_owned(),
        planet: Planet::earth(),
        terrain: to_terrain(&samples, Default::default(), 128).unwrap(),
    }
}

#[test]
fn a_supercontinent_has_a_physical_climate() {
    let world = supercontinent();
    let climate = climate(&world, 32, Params::earth(), &Tune::default());
    assert!(climate.unsettled.is_empty(), "{:?}", climate.unsettled);
    let (checks, grid, land) = checks(&world, &climate);
    assert_physical(&checks);
    // The east coast near the equator is wetter than the interior
    // (Kutzbach and Gallimore 1989).
    let rain = field(&climate, Output::Precipitation)
        .get(Period::Year)
        .unwrap();
    let mean = |lo: f64, hi: f64| {
        let v: Vec<f64> = (0..grid.len())
            .filter(|&i| {
                let (lat, lon) = grid.lat_lon(i);
                land[i] && lat.to_degrees().abs() < 10.0 && (lo..hi).contains(&lon.to_degrees())
            })
            .map(|i| f64::from(rain[i]))
            .collect();
        v.iter().sum::<f64>() / v.len() as f64
    };
    let (interior, east) = (mean(-10.0, 10.0), mean(40.0, 50.0));
    assert!(
        east > 1.3 * interior,
        "east {east:.2} interior {interior:.2}"
    );
}

/// The world Naos, from a local world file that the variable
/// `ISOTHERM_NAOS` names. The world is not in the repository.
#[test]
#[ignore = "needs the world file of Naos"]
fn naos_has_a_physical_climate() {
    let path = std::env::var("ISOTHERM_NAOS").expect("ISOTHERM_NAOS");
    let (_, world) = isotherm_store::WorldFile::open(path).unwrap();
    let climate = climate(&world, 32, Params::earth(), &Tune::default());
    assert!(climate.unsettled.is_empty(), "{:?}", climate.unsettled);
    assert_physical(&checks(&world, &climate).0);
}
