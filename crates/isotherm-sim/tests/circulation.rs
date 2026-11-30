//! The pressure, the winds, and the currents of tier 2.

use std::sync::OnceLock;

use isotherm_fields::{Field, Output, Period};
use isotherm_sim::grid::dot;
use isotherm_sim::zonal::BANDS;
use isotherm_sim::{Grid, Model, Params, STEPS_PER_YEAR};
use isotherm_world::{Planet, World};

const FACE: usize = 32;
const YEARS: u64 = 4;

/// The last year of a run of the Earth preset, with the share of the heat
/// that the currents carry.
struct Run {
    grid: Grid,
    land: Vec<bool>,
    fields: Vec<Field>,
    /// The streamfunction of the gyres, in m³/s.
    psi: Vec<f64>,
}

impl Run {
    fn new(current_heat: f64) -> Run {
        let world = isotherm_import::earth().unwrap();
        let params = Params {
            current_heat,
            ..Params::earth()
        };
        let mut model = Model::with_params(&world, FACE, params);
        model.run(YEARS * u64::from(STEPS_PER_YEAR));
        Run {
            grid: model.grid().clone(),
            land: model.land().to_vec(),
            fields: model.ledger().means.last_year().unwrap().to_vec(),
            psi: model.circulation().streamfunction().to_vec(),
        }
    }

    fn get(&self, output: Output, period: Period) -> &[f32] {
        let k = Output::ALL.iter().position(|&o| o == output).unwrap();
        self.fields[k].get(period).unwrap()
    }

    /// The mean of an output over the cells in a box of latitude and
    /// longitude, in degrees, with only the sea cells if `sea`.
    fn mean(
        &self,
        output: Output,
        period: Period,
        lat: (f64, f64),
        lon: (f64, f64),
        sea: bool,
    ) -> f64 {
        let values = self.get(output, period);
        let (mut sum, mut weight) = (0.0, 0.0);
        for (i, &v) in values.iter().enumerate() {
            let (la, lo) = self.grid.lat_lon(i);
            let (la, lo) = (la.to_degrees(), lo.to_degrees());
            if la < lat.0 || la >= lat.1 || lo < lon.0 || lo >= lon.1 || (sea && self.land[i]) {
                continue;
            }
            sum += f64::from(v) * self.grid.area(i);
            weight += self.grid.area(i);
        }
        assert!(weight > 0.0, "no cells in {lat:?} {lon:?}");
        sum / weight
    }

    fn zonal(&self, output: Output, lat: (f64, f64)) -> f64 {
        self.mean(output, Period::Year, lat, (-180.0, 180.0), false)
    }
}

fn earth() -> &'static Run {
    static RUN: OnceLock<Run> = OnceLock::new();
    RUN.get_or_init(|| Run::new(1.0))
}

fn earth_without_current_heat() -> &'static Run {
    static RUN: OnceLock<Run> = OnceLock::new();
    RUN.get_or_init(|| Run::new(0.0))
}

#[test]
fn the_earth_has_trade_winds() {
    let run = earth();
    for lat in [(0.0, 20.0), (-20.0, 0.0)] {
        let u = run.zonal(Output::WindEast, lat);
        println!("zonal wind at {lat:?}: {u:.2} m/s");
        assert!(u < 0.0, "trade winds at {lat:?}: {u:.2} m/s");
    }
    // The trade winds blow toward the equator.
    assert!(run.zonal(Output::WindNorth, (10.0, 20.0)) < 0.0);
    assert!(run.zonal(Output::WindNorth, (-20.0, -10.0)) > 0.0);
}

#[test]
#[ignore = "closure"]
fn the_earth_has_westerlies() {
    let run = earth();
    for lat in [(35.0, 50.0), (-50.0, -35.0)] {
        let u = run.zonal(Output::WindEast, lat);
        assert!(u > 1.5, "westerlies at {lat:?}: {u:.2} m/s");
    }
    // The trade winds turn into the westerlies between 20° and 35°.
    let sign = |lat: f64| run.zonal(Output::WindEast, (lat - 2.5, lat + 2.5)).signum();
    let turn = (20..=35).find(|&lat| sign(f64::from(lat)) > 0.0);
    assert!(turn.is_some_and(|lat| lat < 35), "no turn: {turn:?}");
}

#[test]
fn the_earth_has_a_monsoon_from_the_contrast_of_land_and_sea() {
    let run = earth();
    // Asia has a high in winter and a low in summer.
    let asia = |m: usize| {
        run.mean(
            Output::Pressure,
            Period::Month(m),
            (30.0, 50.0),
            (70.0, 110.0),
            false,
        )
    };
    let (january, july) = (asia(0), asia(6));
    println!("asia pressure jan {january:.1} jul {july:.1}");
    assert!(
        january - july > 8.0,
        "january {january:.1} hPa, july {july:.1} hPa"
    );
    // The wind over the Arabian Sea blows from the sea in summer and from
    // the land in winter.
    let box_ = ((5.0, 20.0), (55.0, 75.0));
    let wind = |o: Output, m: usize| run.mean(o, Period::Month(m), box_.0, box_.1, true);
    let (u_jan, u_jul) = (wind(Output::WindEast, 0), wind(Output::WindEast, 6));
    let (v_jan, v_jul) = (wind(Output::WindNorth, 0), wind(Output::WindNorth, 6));
    println!("arabian sea jan ({u_jan:.2}, {v_jan:.2}) jul ({u_jul:.2}, {v_jul:.2})");
    assert!(u_jul > 0.0 && v_jul > 0.0, "july ({u_jul:.2}, {v_jul:.2})");
    assert!(
        u_jan < 0.0 && v_jan < 0.0,
        "january ({u_jan:.2}, {v_jan:.2})"
    );
}

#[test]
#[ignore = "closure"]
fn the_gyres_have_strong_currents_at_the_western_edge() {
    let run = earth();
    // The northward transport of the gyres, from the streamfunction.
    let grid = Grid::new(isotherm_sim::gyre::face_size(FACE));
    let mut gradient = vec![[0.0; 3]; grid.len()];
    isotherm_sim::ops::gradient(&grid, &run.psi, &mut gradient);
    let sea = |i: usize| run.psi[i] != 0.0;
    // The neighbor to the west of a cell.
    let west_of = |i: usize| {
        let east = isotherm_sim::circulation::east_north(grid.center(i)).0;
        let e = grid
            .edges(i)
            .iter()
            .min_by(|a, b| dot(a.normal, east).total_cmp(&dot(b.normal, east)));
        e.unwrap().neighbor as usize
    };
    let east_of = |i: usize| {
        let east = isotherm_sim::circulation::east_north(grid.center(i)).0;
        let e = grid
            .edges(i)
            .iter()
            .max_by(|a, b| dot(a.normal, east).total_cmp(&dot(b.normal, east)));
        e.unwrap().neighbor as usize
    };
    // A cell of the western edge has land within two cells to its west. A
    // cell of the interior has no land within three cells on each side.
    let edge = |i: usize| !sea(west_of(i)) || !sea(west_of(west_of(i)));
    let interior = |i: usize| {
        let (mut w, mut e) = (i, i);
        (0..3).all(|_| {
            w = west_of(w);
            e = east_of(e);
            sea(w) && sea(e)
        })
    };
    for (name, lon) in [
        ("North Pacific", (115.0, 250.0)),
        ("North Atlantic", (275.0, 350.0)),
    ] {
        let (mut strip, mut inside) = ((0.0, 0.0), (0.0, 0.0));
        for (i, g) in gradient.iter().enumerate() {
            let (la, lo) = grid.lat_lon(i);
            let (la, lo) = (la.to_degrees(), lo.to_degrees().rem_euclid(360.0));
            if !(15.0..40.0).contains(&la) || lo < lon.0 || lo >= lon.1 || !sea(i) {
                continue;
            }
            let east = isotherm_sim::circulation::east_north(grid.center(i)).0;
            let v = dot(*g, east) / 6.371e6;
            let sums = if edge(i) {
                &mut strip
            } else if interior(i) {
                &mut inside
            } else {
                continue;
            };
            sums.0 += v * grid.area(i);
            sums.1 += grid.area(i);
        }
        let (v_west, v_inside) = (strip.0 / strip.1, inside.0 / inside.1);
        println!("{name}: western edge {v_west:.2} m²/s, interior {v_inside:.2} m²/s");
        assert!(
            v_west > 0.0,
            "{name}: the western edge flows north: {v_west:.2} m²/s"
        );
        assert!(
            v_inside < 0.0,
            "{name}: the interior flows south: {v_inside:.2} m²/s"
        );
        assert!(
            v_west > 4.0 * -v_inside,
            "{name}: {v_west:.2} m²/s, {v_inside:.2} m²/s"
        );
    }
}

#[test]
#[ignore = "closure"]
fn the_currents_warm_the_western_edges_of_the_basins_in_the_middle_latitudes() {
    let lat = (25.0, 40.0);
    let basins = [
        ((120.0, 150.0), (-150.0, -115.0)),
        ((-82.0, -65.0), (-40.0, -10.0)),
    ];
    let contrast = |run: &Run, (west, east): ((f64, f64), (f64, f64))| {
        let sst = |lon| run.mean(Output::SeaSurfaceTemperature, Period::Year, lat, lon, true);
        sst(west) - sst(east)
    };
    for basin in basins {
        let with = contrast(earth(), basin);
        let without = contrast(earth_without_current_heat(), basin);
        println!("west minus east: {with:.2} K, without the heat of the currents {without:.2} K");
        assert!(with > 0.5, "the western edge is warmer: {with:.2} K");
        assert!(
            with - without > 0.5,
            "with {with:.2} K, without {without:.2} K"
        );
    }
}

#[test]
fn the_model_gives_the_pressure_and_the_winds_at_each_step() {
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::new(&world, 16);
    model.step();
    let first = model.air().pressure().to_vec();
    let wind = model.air().wind().to_vec();
    model.step();
    let n = first.len();
    assert!(
        first
            .iter()
            .all(|p| p.is_finite() && (90_000.0..110_000.0).contains(p))
    );
    assert!(wind.iter().all(|w| w.iter().all(|x| x.is_finite())));
    let changed = (0..n)
        .filter(|&i| model.air().pressure()[i] != first[i])
        .count();
    assert!(changed > n / 2, "{changed} of {n} cells changed");
    let mean = model.global_mean(model.air().pressure());
    assert!((mean - 101_325.0).abs() < 100.0, "mean {mean:.0} Pa");
}

#[test]
fn a_run_restored_at_the_end_of_a_month_keeps_its_currents() {
    let world = isotherm_import::earth().unwrap();
    let mut a = Model::new(&world, 16);
    a.run(60);
    let b = Model::restore(&world, a.snapshot()).unwrap();
    assert_eq!(b.circulation().current(), a.circulation().current());
    assert_eq!(b.circulation().base(), a.circulation().base());
    assert_eq!(b.air().state(), a.air().state());
}

/// A world with sea over the whole surface, with the Earth planet that
/// `edit` changes.
fn ocean_with(edit: impl FnOnce(&mut Planet)) -> World {
    let mut planet = Planet::earth();
    edit(&mut planet);
    let mut world = World::flat("Ocean", planet, 16);
    world.terrain.sea_level_m = 100.0;
    world
}

/// The latitude of the first local maximum of the zonal mean pressure
/// poleward of 10° in the northern hemisphere, in degrees.
fn first_high(model: &Model) -> f64 {
    let p = &model.air().zonal().slp_pa;
    let lat = |k: usize| isotherm_sim::zonal::Zonal::band_lat(k).to_degrees();
    (BANDS / 2 + 1..BANDS - 1)
        .find(|&k| lat(k) > 10.0 && p[k] > p[k - 1] && p[k] >= p[k + 1])
        .map_or(f64::NAN, lat)
}

#[test]
fn a_fast_rotator_has_subtropical_highs_and_subpolar_lows() {
    let mut model = Model::new(&ocean_with(|_| {}), 16);
    model.run(60);
    let high = first_high(&model);
    println!("subtropical high at {high}");
    assert!((25.0..=40.0).contains(&high.round()), "{high}");
}

#[test]
fn a_slow_rotator_has_one_cell_from_the_rising_branch_to_each_pole() {
    let mut model = Model::new(
        &ocean_with(|p| p.rotation.sidereal_day_s = 100.0 * 86_164.0),
        16,
    );
    model.run(60);
    let z = model.air().zonal();
    assert!(z.wstar[BANDS / 2] > 0.0 && z.wstar[BANDS / 2 - 1] > 0.0);
    let high = (BANDS / 2..BANDS)
        .max_by(|&a, &b| z.slp_pa[a].total_cmp(&z.slp_pa[b]))
        .unwrap();
    let lat = isotherm_sim::zonal::Zonal::band_lat(high).to_degrees();
    assert!(lat > 60.0, "the highest pressure is at {lat}°");
}

#[test]
fn a_tidally_locked_world_has_winds_toward_the_point_under_the_star() {
    let world = ocean_with(|p| p.lock());
    let mut model = Model::new(&world, 16);
    model.run(u64::from(STEPS_PER_YEAR));
    let grid = model.grid();
    let t = model.sea_level_temperature_k();
    let hot = (0..t.len()).max_by(|&a, &b| t[a].total_cmp(&t[b])).unwrap();
    let star = grid.center(hot);
    let (mut toward, mut total) = (0, 0);
    for (i, w) in model.air().wind().iter().enumerate() {
        let d = grid.center(i);
        let angle = dot(d, star).clamp(-1.0, 1.0).acos().to_degrees();
        if !(20.0..80.0).contains(&angle) {
            continue;
        }
        // The direction toward the point under the star, along the sphere.
        let to_star = isotherm_sim::ops::tangent_part(star, d);
        total += 1;
        if dot(*w, to_star) > 0.0 {
            toward += 1;
        }
    }
    println!("{toward} of {total}");
    assert!(toward * 10 >= total * 9, "{toward} of {total} cells");
}

#[test]
fn a_run_restored_with_the_air_continues_like_an_unbroken_run() {
    let world = isotherm_import::earth().unwrap();
    let mut a = Model::new(&world, 16);
    a.run(45);
    let mut b = Model::restore(&world, a.snapshot()).unwrap();
    a.run(20);
    b.run(20);
    assert_eq!(a.air().state(), b.air().state());
    assert_eq!(a.air().pressure(), b.air().pressure());
    assert_eq!(a.air().wind(), b.air().wind());
}

#[test]
fn a_world_file_without_the_air_restores_and_runs() {
    let world = isotherm_import::earth().unwrap();
    let mut a = Model::new(&world, 16);
    a.run(45);
    let mut state = a.snapshot();
    assert!(!state.air.is_empty());
    state.air.clear();
    let mut b = Model::restore(&world, state).unwrap();
    b.run(10);
    assert!(b.air().is_healthy());
    assert!(
        b.air()
            .wind()
            .iter()
            .all(|w| w.iter().all(|x| x.is_finite()))
    );
    // A state of the wrong size is a state that the model does not know.
    let mut state = a.snapshot();
    state.air.pop();
    assert!(Model::restore(&world, state).is_ok());
}
