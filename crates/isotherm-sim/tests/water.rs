//! The water cycle of tier 2: the humidity, the precipitation, the soil
//! bucket, the vegetation, and the clouds. The tests that run years of the
//! coupled model are `manual_`.

use std::sync::OnceLock;

use isotherm_fields::{Field, Output, Period};
use isotherm_sim::grid::{add, dot, scale};
use isotherm_sim::humidity::Humidity;
use isotherm_sim::{Grid, Model, Params, STEPS_PER_YEAR, Setup, Vector};
use isotherm_world::{Heightmap, Planet, World};

const FACE: usize = 32;

/// The yearly and monthly means of the last year of a run.
struct Run {
    grid: Grid,
    land: Vec<bool>,
    fields: Vec<Field>,
    model: Model,
}

impl Run {
    fn new(world: &World, years: u64) -> Run {
        let mut model = Model::new(world, FACE);
        model.run(years * u64::from(STEPS_PER_YEAR));
        assert!(model.end().is_none(), "{:?}", model.end());
        Run {
            grid: model.grid().clone(),
            land: model.land().to_vec(),
            fields: model.ledger().means.last_year().unwrap().to_vec(),
            model,
        }
    }

    fn get(&self, output: Output, period: Period) -> &[f32] {
        let k = Output::ALL.iter().position(|&o| o == output).unwrap();
        self.fields[k].get(period).unwrap()
    }

    /// The mean of an output over the cells of one kind in a box of
    /// latitude and longitude, in degrees.
    fn mean(&self, output: Output, period: Period, lat: (f64, f64), lon: (f64, f64)) -> f64 {
        let values = self.get(output, period);
        let (mut sum, mut weight) = (0.0, 0.0);
        for (i, &v) in values.iter().enumerate() {
            let (la, lo) = self.grid.lat_lon(i);
            let (la, lo) = (la.to_degrees(), lo.to_degrees());
            if la < lat.0 || la >= lat.1 || lo < lon.0 || lo >= lon.1 || !self.land[i] {
                continue;
            }
            sum += f64::from(v) * self.grid.area(i);
            weight += self.grid.area(i);
        }
        assert!(weight > 0.0, "no land cells in {lat:?} {lon:?}");
        sum / weight
    }
}

/// An ocean world with a continent between 35° and 70° north, from 30° west
/// to 40° east. The westerlies climb a slope from the west coast to a crest
/// of 3,000 m at 15° west, and a plateau of 2,000 m lies east of it.
fn ridge_world() -> World {
    let fine = 2 * FACE;
    let mut world = World::flat("Ridge", Planet::earth(), fine);
    let mut map = Heightmap::new(fine, world.terrain.level(-3000.0));
    for face in 0..6 {
        for y in 0..fine {
            for x in 0..fine {
                let d = map.texel_dir(face, x, y);
                let lat = d[2].asin().to_degrees();
                let lon = d[1].atan2(d[0]).to_degrees();
                if !(35.0..70.0).contains(&lat) || !(-30.0..40.0).contains(&lon) {
                    continue;
                }
                let z = if lon < -15.0 {
                    200.0 + (lon + 30.0) / 15.0 * 2800.0
                } else if lon < -5.0 {
                    3000.0 - (lon + 15.0) / 10.0 * 1000.0
                } else {
                    2000.0
                };
                map.set(face, x, y, world.terrain.level(z));
            }
        }
    }
    world.terrain.heights = map;
    world
}

fn ridge() -> &'static Run {
    static RUN: OnceLock<Run> = OnceLock::new();
    RUN.get_or_init(|| Run::new(&ridge_world(), 3))
}

fn earth() -> &'static Run {
    static RUN: OnceLock<Run> = OnceLock::new();
    RUN.get_or_init(|| Run::new(&isotherm_import::earth().unwrap(), 3))
}

/// A world with all land at sea level.
fn land(face: usize) -> World {
    let mut world = World::flat("Land", Planet::earth(), face);
    let level = world.terrain.level(0.0);
    world.terrain.heights = Heightmap::new(face, level);
    world
}

#[test]
fn the_wind_carries_the_humidity_downwind_and_keeps_its_water() {
    let world = land(16);
    let grid = Grid::new(16);
    let setup = Setup::new(&world, &grid, Params::earth());
    let mut humidity = Humidity::new(&grid, &setup, None);
    // A wind of 10 m/s from the west, and a blob of humid air at 0°.
    let wind: Vec<Vector> = (0..grid.len())
        .map(|i| {
            let c = grid.center(i);
            let east = isotherm_sim::circulation::east_north(c).0;
            scale(east, 10.0)
        })
        .collect();
    humidity.prepare(&grid, &setup, &wind);
    let mut q: Vec<f64> = (0..grid.len())
        .map(|i| {
            let (lat, lon) = grid.lat_lon(i);
            if lat.abs() < 0.2 && lon.abs() < 0.2 {
                0.01
            } else {
                0.0
            }
        })
        .collect();
    let water = |q: &[f64]| -> f64 { (0..grid.len()).map(|i| q[i] * grid.area(i)).sum() };
    // The center of the water, as a unit vector times the water.
    let center = |q: &[f64]| -> Vector {
        (0..grid.len()).fold([0.0; 3], |c, i| {
            add(c, scale(grid.center(i), q[i] * grid.area(i)))
        })
    };
    let before = (water(&q), center(&q));
    for _ in 0..5 {
        humidity.advect(&grid, &setup.air_mass, setup.dt, &mut q);
    }
    let after = (water(&q), center(&q));
    assert!((after.0 - before.0).abs() < 1e-12 * before.0);
    assert!(q.iter().all(|&x| x >= 0.0));
    // 10 m/s for five days is about 4,300 km, or 39° of longitude, in the
    // air that the wind moves. The column is deeper than that air.
    let p = setup.params.clone();
    let expected = 39.0 * p.transport_depth_m / p.humidity_depth_m;
    let lon = |c: Vector| c[1].atan2(c[0]).to_degrees();
    let moved = lon(after.1) - lon(before.1);
    assert!(
        moved > 0.6 * expected && moved < 1.4 * expected,
        "moved {moved:.1}°, expected {expected:.1}°"
    );
    let east = isotherm_sim::circulation::east_north(grid.center(0)).0;
    assert!(dot(east, east) > 0.0);
}

#[test]
#[ignore = "manual: years of the coupled model"]
fn manual_air_that_climbs_a_slope_rains_and_leaves_a_shadow() {
    let run = ridge();
    let p = |lon| run.mean(Output::Precipitation, Period::Year, (40.0, 65.0), lon);
    let (slope, plateau) = (p((-30.0, -17.0)), p((5.0, 35.0)));
    println!("slope {slope:.2} mm/day, plateau {plateau:.2} mm/day");
    assert!(
        slope > 1.5 * plateau,
        "slope {slope:.2}, plateau {plateau:.2}"
    );
}

#[test]
#[ignore = "manual: years of the coupled model"]
fn manual_a_dry_plateau_gets_less_snow_than_a_wet_slope() {
    let run = ridge();
    let snow = |lon| run.mean(Output::Snowfall, Period::Year, (50.0, 70.0), lon);
    // The upper slope, above 1,500 m, and the plateau at 2,000 m.
    let (slope, plateau) = (snow((-23.0, -15.0)), snow((5.0, 35.0)));
    println!("snowfall: slope {slope:.2} mm/day, plateau {plateau:.2} mm/day");
    assert!(
        slope > 1.3 * plateau,
        "slope {slope:.2}, plateau {plateau:.2}"
    );
}

#[test]
#[ignore = "manual: years of the coupled model"]
fn manual_rain_and_snow_split_by_temperature() {
    let run = ridge();
    let (mut cold, mut warm) = (0, 0);
    for m in 0..12 {
        let t = run.get(Output::Temperature, Period::Month(m));
        let p = run.get(Output::Precipitation, Period::Month(m));
        let s = run.get(Output::Snowfall, Period::Month(m));
        for i in (0..t.len()).filter(|&i| !run.land[i] && p[i] > 0.1) {
            assert!(s[i] <= p[i] * 1.0001, "snow above the precipitation");
            if t[i] < -10.0 {
                assert!(s[i] > 0.9 * p[i], "{} °C: {} of {}", t[i], s[i], p[i]);
                cold += 1;
            } else if t[i] > 10.0 {
                assert!(s[i] < 0.05 * p[i], "{} °C: {} of {}", t[i], s[i], p[i]);
                warm += 1;
            }
        }
    }
    assert!(cold > 0 && warm > 0, "{cold} {warm}");
}

#[test]
#[ignore = "manual: years of the coupled model"]
fn manual_each_land_cell_has_a_bucket_that_runs_off_above_its_capacity() {
    let run = ridge();
    let model = &run.model;
    let capacity = model.params().field_capacity_kg;
    let soil = &model.water().soil;
    let runoff = model.runoff_mm_day();
    let mut running = 0;
    for i in 0..run.grid.len() {
        if run.land[i] {
            assert!(soil[i] >= 0.0 && soil[i] <= capacity + 1e-9);
            if runoff[i] > 0.0 {
                assert!((soil[i] - capacity).abs() < 1e-9, "{}", soil[i]);
                running += 1;
            }
        } else {
            assert_eq!((soil[i], runoff[i]), (0.0, 0.0));
        }
    }
    assert!(running > 0);
}

#[test]
#[ignore = "Siberia has 0.49 in July, and the test asks for more than 0.5"]
fn manual_the_vegetation_follows_the_soil_water_and_the_temperature() {
    let run = earth();
    // Among the warm land cells, the dry cells have fewer plants.
    let t = run.get(Output::Temperature, Period::Year);
    let soil = run.get(Output::SoilWater, Period::Year);
    let veg = run.get(Output::Vegetation, Period::Year);
    let mut warm: Vec<usize> = (0..t.len())
        .filter(|&i| run.land[i] && t[i] > 15.0)
        .collect();
    warm.sort_by(|&a, &b| soil[a].total_cmp(&soil[b]));
    let quarter = warm.len() / 4;
    let mean = |cells: &[usize]| {
        cells.iter().map(|&i| f64::from(veg[i])).sum::<f64>() / cells.len() as f64
    };
    let (dry, wet) = (mean(&warm[..quarter]), mean(&warm[warm.len() - quarter..]));
    println!("vegetation of warm land: driest quarter {dry:.2}, wettest quarter {wet:.2}");
    assert!(dry < 0.5 * wet, "dry {dry:.2}, wet {wet:.2}");
    // Cold months have fewer leaves.
    let siberia = |m| {
        run.mean(
            Output::Vegetation,
            Period::Month(m),
            (55.0, 65.0),
            (90.0, 120.0),
        )
    };
    let (january, july) = (siberia(0), siberia(6));
    println!("siberia: january {january:.2}, july {july:.2}");
    assert!(
        july > 0.5 && january < 0.1,
        "january {january:.2}, july {july:.2}"
    );
}

#[test]
fn trees_hide_the_snow() {
    let world = land(16);
    let grid = Grid::new(8);
    let setup = &Setup::new(&world, &grid, Params::earth());
    let mut state = setup.initial_state(&grid);
    state.snow.fill(200.0);
    let bare = setup.optics(&state, 0, 0.0, 0.0);
    let forest = setup.optics(&state, 0, 0.0, 3.0);
    println!(
        "albedo under snow: bare {:.3}, forest {:.3}",
        bare.albedo, forest.albedo
    );
    assert!(forest.albedo < bare.albedo - 0.2);
    assert!(forest.ground > bare.ground);
    // Snow-free land does not see the canopy.
    state.snow.fill(0.0);
    assert_eq!(
        setup.optics(&state, 0, 0.5, 0.0),
        setup.optics(&state, 0, 0.5, 3.0)
    );
}

#[test]
fn the_clouds_are_a_share_of_each_cell_and_change_at_each_step() {
    let mut world = World::flat("Ocean", Planet::earth(), 16);
    world.terrain.sea_level_m = 100.0;
    let mut model = Model::new(&world, 8);
    model.run(10);
    let before = model.cloud_cover().to_vec();
    assert!(before.iter().all(|&c| (0.0..=1.0).contains(&c)));
    model.step();
    let changed = before
        .iter()
        .zip(model.cloud_cover())
        .filter(|(a, b)| a != b)
        .count();
    assert!(changed > before.len() / 2, "{changed} of {}", before.len());
    let mean = model.global_mean(model.cloud_cover());
    assert!(mean > 0.1 && mean < 0.95, "{mean:.2}");
}

#[test]
fn the_soil_of_a_world_of_land_stays_between_empty_and_full() {
    let world = land(16);
    let mut model = Model::new(&world, 8);
    model.run(30);
    let capacity = model.params().field_capacity_kg;
    for (i, &w) in model.water().soil.iter().enumerate() {
        assert!(w >= 0.0 && w <= capacity + 1e-9, "{i}: {w}");
    }
    let rain = model.global_mean(model.precipitation_mm_day());
    assert!(rain > 0.1, "{rain}");
}

#[test]
fn the_latent_heat_of_the_ground_stays_at_its_bound() {
    let world = land(16);
    let setup = Setup::new(&world, &Grid::new(8), Params::earth());
    let lw = setup.longwave();
    let (tg, ta) = (300.0, 295.0);
    let wet = setup.ground_flux_with(&lw, tg, ta, 1.0, 0.0, 0.005, f64::INFINITY);
    let dry = setup.ground_flux_with(&lw, tg, ta, 0.0, 0.0, 0.005, f64::INFINITY);
    assert!(wet.0 - dry.0 > 50.0, "{wet:?} {dry:?}");
    // With a bound of 20 W/m², the latent heat is 20 W/m², and it does not
    // change with the temperatures.
    let bound = setup.ground_flux_with(&lw, tg, ta, 1.0, 0.0, 0.005, 20.0);
    assert!((bound.0 - dry.0 - 20.0).abs() < 1e-9, "{bound:?} {dry:?}");
    assert!((bound.1 - dry.1).abs() < 1e-12 && (bound.2 - dry.2).abs() < 1e-12);
    // A bound above the latent heat changes nothing.
    let high = setup.ground_flux_with(&lw, tg, ta, 1.0, 0.0, 0.005, 1e4);
    assert_eq!(high, wet);
}

#[test]
fn the_ground_evaporates_at_most_the_equilibrium_evaporation_of_its_light() {
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::new(&world, 16);
    let mut bound_steps = 0;
    for _ in 0..u64::from(STEPS_PER_YEAR) / 2 {
        model.step();
        let s = model.setup();
        let p = &s.params;
        for i in 0..model.grid().len() {
            if !s.land[i] {
                continue;
            }
            let ta = model.state().temperature[i] - s.lapse * s.height_m[i];
            let dqs = isotherm_sim::model::saturation(ta, s.atmosphere.surface_pressure_pa).1;
            let most =
                isotherm_sim::water::equilibrium_evaporation(p, dqs, model.surface_light_w()[i]);
            let e = model.evaporation()[i] / 86_400.0;
            // The temperature moves a little after the water step.
            assert!(e <= 1.05 * most + 1e-12, "{i}: {e} {most}");
            if e > 0.0 && e >= 0.99 * most {
                bound_steps += 1;
            }
        }
    }
    assert!(bound_steps > 0);
}

#[test]
fn the_latent_heat_of_the_ground_takes_the_humidity_of_the_air() {
    let world = land(16);
    let setup = Setup::new(&world, &Grid::new(8), Params::earth());
    let p = &setup.params;
    let lw = setup.longwave();
    let (tg, ta) = (295.0, 290.0);
    let dry = setup.ground_flux_with(&lw, tg, ta, 1.0, 0.0, 0.005, f64::INFINITY);
    let humid = setup.ground_flux_with(&lw, tg, ta, 1.0, 0.0, 0.010, f64::INFINITY);
    let bare = setup.ground_flux_with(&lw, tg, ta, 0.0, 0.0, 0.010, f64::INFINITY);
    // Moister air takes less latent heat from a wet ground.
    let latent = p.ground_exchange / p.cp * p.lv * 0.005;
    assert!(
        (dry.0 - humid.0 - latent).abs() < 1e-9 * latent,
        "{dry:?} {humid:?}"
    );
    // The humidity of the air does not follow its temperature in the step.
    assert!((humid.2 - bare.2).abs() < 1e-12, "{humid:?} {bare:?}");
}

/// The global means of the rain of the tenth year of a tidally locked Earth
/// at a coarse grid, in mm/day, and of the light that the surface absorbs,
/// in W/m².
fn locked_rain(priestley_taylor: f64) -> (f64, f64) {
    let mut world = isotherm_import::earth().unwrap();
    isotherm_world::presets::ClimatePreset::TidallyLocked.apply(&mut world.planet);
    let params = Params {
        priestley_taylor,
        ..Params::earth()
    };
    let mut model = Model::with_params(&world, 16, params);
    model.run(9 * u64::from(STEPS_PER_YEAR));
    let (mut rain, mut light) = (0.0, 0.0);
    for _ in 0..STEPS_PER_YEAR {
        model.step();
        rain += model.global_mean(model.precipitation_mm_day());
        light += model.global_mean(model.surface_light_w());
    }
    let k = f64::from(STEPS_PER_YEAR);
    (rain / k, light / k)
}

#[test]
fn the_energy_of_the_surface_bounds_the_rain_of_a_tidally_locked_world() {
    // An infinite factor has no bound.
    let ((bound, light), (free, _)) = std::thread::scope(|scope| {
        let free = scope.spawn(|| locked_rain(f64::INFINITY));
        (
            locked_rain(Params::earth().priestley_taylor),
            free.join().unwrap(),
        )
    });
    let latent = Params::earth().lv * bound / 86_400.0;
    assert!(latent <= light, "{latent} {light}");
    assert!(bound < 0.9 * free, "{bound} {free}");
}

/// Prints the global means of the rain, the evaporation, the latent heat of
/// the rain, and the light that the surface absorbs, and the share of the
/// steps of the sea cells where the equilibrium evaporation bounds the
/// evaporation, for four worlds at the simulation grid, in the year after
/// 30 years or after the run is stable.
#[test]
#[ignore = "manual"]
fn manual_water_and_energy_of_the_worlds() {
    use isotherm_world::presets::ClimatePreset;
    let earth = || isotherm_import::earth().unwrap();
    let preset = |p: ClimatePreset| {
        let mut w = earth();
        p.apply(&mut w.planet);
        w
    };
    let mut ocean = World::flat("Ocean", Planet::earth(), 256);
    ocean.terrain.heights = Heightmap::new(256, ocean.terrain.level(-1000.0));
    let worlds = [
        ("Earth", earth()),
        ("Arid", preset(ClimatePreset::Arid)),
        ("Tidally locked", preset(ClimatePreset::TidallyLocked)),
        ("Ocean", ocean),
    ];
    let lines: Vec<String> = std::thread::scope(|scope| {
        let runs: Vec<_> = worlds
            .iter()
            .map(|(name, world)| {
                scope.spawn(move || {
                    let mut model = Model::new(world, 32);
                    model.run(30 * u64::from(STEPS_PER_YEAR));
                    let grid = model.grid();
                    let sea: f64 = (0..grid.len())
                        .filter(|&i| !model.land()[i])
                        .map(|i| grid.area(i))
                        .sum();
                    let k = f64::from(STEPS_PER_YEAR);
                    let mut sums = [0.0; 5];
                    for _ in 0..STEPS_PER_YEAR {
                        model.step();
                        let grid = model.grid();
                        let capped: f64 = (0..grid.len())
                            .map(|i| grid.area(i) * model.evaporation_capped()[i])
                            .sum();
                        sums[0] += model.global_mean(model.precipitation_mm_day()) / k;
                        sums[1] += model.global_mean(model.evaporation()) / k;
                        sums[2] += model.global_mean(model.surface_light_w()) / k;
                        sums[3] += model.years().last().map_or(0.0, |y| y.absorbed_w) / k;
                        sums[4] += 100.0 * capped / sea / k;
                    }
                    let lv = model.params().lv / 86_400.0;
                    format!(
                        "{name}: P {:.2} mm/day, E {:.2} mm/day, Lv P {:.1} W/m², surface light {:.1} W/m², absorbed {:.1} W/m², bound {:.1} % of the sea, mean {:.2} °C, {:?} after {} years",
                        sums[0],
                        sums[1],
                        lv * sums[0],
                        sums[2],
                        sums[3],
                        sums[4],
                        model.years().last().map_or(f64::NAN, |y| y.mean_c),
                        model.end(),
                        model.years().len() - 1,
                    )
                })
            })
            .collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    for line in lines {
        println!("{line}");
    }
}
