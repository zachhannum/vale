//! Snow, sea ice, and the albedo of each band of the light of the star.

use isotherm_fields::{Output, Period};
use isotherm_sim::{Fine, Grid, Model, Params, STEPS_PER_YEAR, Setup};
use isotherm_world::{Heightmap, Planet, World};

const FACE: usize = 16;

/// A world with all land at sea level.
fn land() -> World {
    let mut world = World::flat("Land", Planet::earth(), FACE);
    let level = world.terrain.level(0.0);
    world.terrain.heights = Heightmap::new(FACE, level);
    world
}

/// A world with sea over the whole surface.
fn ocean(planet: Planet) -> World {
    let mut world = World::flat("Ocean", planet, FACE);
    world.terrain.sea_level_m = 100.0;
    world
}

/// The mean ice cover of a period over the cells between two latitudes,
/// weighted by area.
fn cover(model: &Model, period: Period, south: f64, north: f64) -> f64 {
    let grid = model.grid();
    let values = model.means().field(Output::IceCover).get(period).unwrap();
    let (mut sum, mut weight) = (0.0, 0.0);
    for (i, &v) in values.iter().enumerate() {
        let lat = grid.lat_lon(i).0.to_degrees();
        if lat > south && lat < north {
            sum += f64::from(v) * grid.area(i);
            weight += grid.area(i);
        }
    }
    sum / weight
}

/// The yearly mean ice cover of the planet after `years` years.
fn yearly_ice(world: &World, params: Params, years: u64) -> f64 {
    let mut model = Model::with_params(world, FACE, params);
    model.run(years * u64::from(STEPS_PER_YEAR));
    cover(&model, Period::Year, -90.0, 90.0)
}

/// Params with the albedo of snow and ice equal to the albedo of the
/// surface under them.
fn no_feedback() -> Params {
    let mut p = Params::earth();
    p.albedo_snow = p.albedo_land;
    p.albedo_ice = p.albedo_sea;
    p
}

#[test]
fn snow_and_ice_reflect_less_of_the_light_of_a_red_dwarf() {
    let p = Params::earth();
    let sun = Planet::earth().star.visible_fraction();
    let mut star = Planet::earth().star;
    star.temperature_k = 3200.0;
    let red = star.visible_fraction();
    assert!(p.albedo(p.albedo_snow, red) < p.albedo(p.albedo_snow, sun) - 0.03);
    assert!(p.albedo(p.albedo_ice, red) < p.albedo(p.albedo_ice, sun) - 0.03);
    assert!((p.albedo(p.albedo_sea, red) - p.albedo(p.albedo_sea, sun)).abs() < 1e-12);
}

#[test]
fn the_air_over_high_ground_reflects_and_absorbs_less_of_the_light() {
    let p = Params::earth();
    let g = Planet::earth().gravity;
    let lapse = p.lapse(g);
    // Table 1-5 of Stull (2017): 54.019 kPa at 5 km and 101.325 kPa at sea
    // level.
    assert_eq!(p.air_mass_above(0.0, lapse, g), 1.0);
    let mass = p.air_mass_above(5000.0, lapse, g);
    assert!((mass - 54.019 / 101.325).abs() < 0.005, "{mass}");

    let mut world = land();
    world.terrain.heights = Heightmap::new(FACE, world.terrain.level(5000.0));
    let grid = Grid::new(FACE);
    let high = Setup::new(&world, &grid, Params::earth());
    let low = Setup::new(&land(), &grid, Params::earth());
    let (h, l) = (&high, &low);
    let air =
        |s: &isotherm_sim::Setup, k: usize| 1.0 - s.land_albedo[0][k] - s.land_ground_share[0][k];
    // Thin air hides less of the dark ground and less of the bright snow.
    assert!(h.land_albedo[0][0] < l.land_albedo[0][0]);
    assert!(h.land_albedo[0][1] > l.land_albedo[0][1]);
    for k in 0..2 {
        assert!(h.land_ground_share[0][k] > l.land_ground_share[0][k]);
        // The air absorbs about in proportion to its mass.
        let ratio = air(h, k) / air(l, k);
        assert!((ratio - mass).abs() < 0.1, "{ratio} {mass}");
    }
}

#[test]
fn a_peak_reaches_out_of_the_air_that_the_ground_warms() {
    let s = &Setup::new(&land(), &Grid::new(FACE), Params::earth());
    let (ta, ts) = (270.0, 275.0);
    // Bands at or below the mean height of the cell keep all the warmth of
    // the ground.
    assert_eq!(s.band_temperature(ta, ts, 0.0), ts);
    let low = s.band_temperature(ta, ts, -500.0);
    assert!((low - (ts + s.lapse * 500.0)).abs() < 1e-9);
    // A band high above the mean takes the free air at its height.
    let peak = s.band_temperature(ta, ts, 4000.0);
    assert!((peak - (ta - s.lapse * 4000.0)).abs() < 0.1, "{peak}");
    // In between, it takes a part of the warmth.
    let mid = s.band_temperature(ta, ts, 500.0);
    let free = ta - s.lapse * 500.0;
    assert!(mid > free + 1.0 && mid < free + (ts - ta), "{mid}");
}

#[test]
#[ignore = "manual: years of the coupled model"]
fn manual_the_same_insolation_melts_more_ice_around_a_red_dwarf() {
    // The red dwarf has the luminosity and the mass of the Sun, so the
    // insolation and the orbit are the same.
    let sun = Planet::earth();
    let mut red = sun.clone();
    red.star.temperature_k = 3200.0;
    let years = 10;
    let ice_sun = yearly_ice(&ocean(sun), Params::earth(), years);
    let ice_red = yearly_ice(&ocean(red), Params::earth(), years);
    assert!(ice_sun > 0.02, "{ice_sun}");
    // The ocean carries heat to the edge of the ice, so the albedo sets
    // less of the extent than in a model with no ocean transport.
    assert!(ice_red < 0.95 * ice_sun, "{ice_red} {ice_sun}");
}

#[test]
#[ignore = "manual: years of the coupled model"]
fn manual_snow_grows_in_winter_and_melts_in_summer() {
    let mut model = Model::new(&land(), FACE);
    model.run(3 * u64::from(STEPS_PER_YEAR));
    let march = cover(&model, Period::Month(2), 45.0, 70.0);
    let august = cover(&model, Period::Month(7), 45.0, 70.0);
    assert!(march > 0.05, "{march}");
    assert!(august < 0.03, "{august}");
    // The south has its winter in the other half of the year.
    let south_march = cover(&model, Period::Month(2), -70.0, -45.0);
    let south_august = cover(&model, Period::Month(7), -70.0, -45.0);
    assert!(south_march < 0.01, "{south_march}");
    assert!(south_august > 0.05, "{south_august}");
}

#[test]
#[ignore = "manual: years of the coupled model"]
fn manual_a_dimmer_star_gives_more_ice_than_a_straight_line_predicts() {
    let years = 12;
    let ice = |params: Params, factor: f64| {
        let mut planet = Planet::earth();
        planet.star.luminosity_w *= factor;
        yearly_ice(&ocean(planet), params, years)
    };
    let [a, b, c] = [1.0, 0.95, 0.9].map(|f| ice(Params::earth(), f));
    // The line through the first two points predicts the third.
    let line = 2.0 * b - a;
    assert!(c > line + 0.01, "{a} {b} {c}");
    // Without the feedback, the same dimming adds less ice. On a world of
    // sea, the snow lies only on the ice, so it takes the albedo of the sea.
    let mut flat = no_feedback();
    flat.albedo_snow = flat.albedo_sea;
    let [d, e] = [1.0, 0.9].map(|f| ice(flat.clone(), f));
    // The ocean carries heat to the edge of the ice, so the albedo sets
    // less of the extent than in a model with no ocean transport.
    assert!(c - a > 1.2 * (e - d), "{a} {c} {d} {e}");
}

#[test]
fn the_degree_days_follow_the_spread_of_the_temperature() {
    let p = Params::earth();
    let sd = p.temperature_sd_k;
    // At a mean of 0 °C, the mean of the positive half of a normal spread.
    let zero = p.positive_degrees(273.15);
    assert!(
        (zero - sd / (2.0 * std::f64::consts::PI).sqrt()).abs() < 1e-6,
        "{zero}"
    );
    assert!((p.positive_degrees(273.15 + 25.0) - 25.0).abs() < 1e-3);
    assert!(p.positive_degrees(273.15 - 25.0) < 1e-4);
    assert!((p.snow_share(p.rain_snow_k) - 0.5).abs() < 1e-6);
    assert!(p.snow_share(p.rain_snow_k - 20.0) > 0.999);
}

#[test]
fn rough_terrain_has_less_snow_cover() {
    let p = Params::earth();
    assert_eq!(p.snow_cover(0.0, 0.0), 0.0);
    assert!((p.snow_cover(1000.0, 0.0) - 0.95).abs() < 1e-6);
    assert!(p.snow_cover(50.0, 2000.0) < 0.5 * p.snow_cover(50.0, 0.0));
}

#[test]
#[ignore = "manual: years of the coupled model"]
fn manual_equatorial_peaks_keep_snow_only_above_5000_m() {
    // A belt of land 1,000 m high along the equator, in a sea 3,000 m deep.
    // In each step of 60° of longitude, a quarter of each cell is a peak of
    // one height. Tropical glaciers have their equilibrium line near 4,900
    // to 5,400 m.
    let peaks = [1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0];
    let step = |lon: f64| (((lon.to_degrees() + 180.0) / 60.0) as usize).min(5);
    let n = 32;
    let fine = 4 * n;
    let mut world = World::flat("Belt", Planet::earth(), fine);
    let mut map = Heightmap::new(fine, world.terrain.level(-3000.0));
    let grid = Grid::new(n);
    for i in 0..grid.len() {
        let (lat, lon) = grid.lat_lon(i);
        if lat.to_degrees().abs() < 12.0 {
            let (face, x, y) = grid.face_xy(i);
            for dy in 0..4 {
                for dx in 0..4 {
                    let peak = dx < 2 && dy < 2;
                    let z = if peak { peaks[step(lon)] } else { 1000.0 };
                    map.set(face, 4 * x + dx, 4 * y + dy, world.terrain.level(z));
                }
            }
        }
    }
    world.terrain.heights = map;
    let mut model = Model::new(&world, n);
    model.run(10 * u64::from(STEPS_PER_YEAR));
    let field = model.means().field(Output::IceCover);
    let mut cover = [[0.0; 12]; 6];
    let mut count = [0.0; 6];
    for (i, _) in model.land().iter().enumerate().filter(|(_, land)| **land) {
        let (lat, lon) = grid.lat_lon(i);
        if lat.to_degrees().abs() < 8.0 {
            for (m, c) in cover[step(lon)].iter_mut().enumerate() {
                *c += f64::from(field.get(Period::Month(m)).unwrap()[i]);
            }
            count[step(lon)] += 1.0;
        }
    }
    let least: [f64; 6] =
        std::array::from_fn(|k| cover[k].iter().fold(f64::MAX, |a, &c| a.min(c / count[k])));
    let most: [f64; 6] =
        std::array::from_fn(|k| cover[k].iter().fold(0.0, |a: f64, &c| a.max(c / count[k])));
    // Snow on the peaks of 6,000 m lasts all year. It covers at most the
    // quarter of each cell under the peak.
    assert!(most[..5].iter().all(|&c| c < 0.02), "{most:?}");
    assert!(least[5] > 0.15, "{least:?}");
    // At the resolution of the terrain, the snow lies on the peaks of
    // 6,000 m and not on the land at 1,000 m around them.
    let lapse = model.setup().lapse;
    let fine = Fine::new(&world, &grid, lapse);
    let t = model.means().field(Output::Temperature);
    let i = (0..grid.len())
        .find(|&i| {
            let (lat, lon) = grid.lat_lon(i);
            model.land()[i] && lat.abs() < 0.05 && step(lon) == 5
        })
        .unwrap();
    let (face, x, y) = grid.face_xy(i);
    for m in 0..12 {
        let period = Period::Month(m);
        let (t, c) = (t.get(period).unwrap(), field.get(period).unwrap());
        let thresholds = fine.thresholds(t, c);
        let mut cover = vec![0.0; fine.face_size() * fine.face_size()];
        fine.cover_face(t, &thresholds, face, |v| v, &mut cover);
        let at = |dx: usize, dy: usize| cover[(4 * y + dy) * fine.face_size() + 4 * x + dx];
        // The cover of the cell is a little less than the share of its
        // peaks, so the peaks are not all under full cover.
        assert!(at(0, 0) > 0.7 && at(1, 1) > 0.7, "month {m}: {}", at(0, 0));
        assert!(at(3, 3) < 0.1, "month {m}: {}", at(3, 3));
    }
}

#[test]
fn the_albedo_of_the_floes_drops_over_the_last_kelvin_below_the_melting_point() {
    let p = Params::earth();
    let m = p.melting_k;
    for snow in [0.0, 0.4, 1.0] {
        let mix = |a: [f64; 2], b: [f64; 2]| -> [f64; 2] {
            std::array::from_fn(|k| a[k] * (1.0 - snow) + b[k] * snow)
        };
        let dry = mix(p.albedo_ice, p.albedo_snow);
        assert_eq!(p.floe_albedo(snow, m - 5.0), dry);
        assert_eq!(p.floe_albedo(snow, m - 1.0), dry);
        let wet = p.floe_albedo(snow, m);
        let half = p.floe_albedo(snow, m - 0.5);
        let drop = mix(p.albedo_melt_ice, p.albedo_melt_snow);
        for b in 0..2 {
            assert!((dry[b] - wet[b] - drop[b]).abs() < 1e-12);
            assert!((half[b] - 0.5 * (dry[b] + wet[b])).abs() < 1e-12);
        }
    }
}

#[test]
fn the_share_of_thick_ice_counts_the_volume_of_the_floes_over_the_limit() {
    let world = ocean(Planet::earth());
    let model = Model::new(&world, FACE);
    let grid = Grid::new(FACE);
    let mut state = model.snapshot();
    state.ice_m.fill(0.0);
    state.ice_fraction.fill(0.0);
    // Floes of 2 m in cell 0 and of 12 m in cell 1.
    state.ice_m[0] = 1.0;
    state.ice_fraction[0] = 0.5;
    state.ice_m[1] = 6.0;
    state.ice_fraction[1] = 0.5;
    let (share, thickest) = state.thick_ice(&grid, 10.0);
    let (a0, a1) = (grid.area(0), grid.area(1));
    assert!(
        (share - 6.0 * a1 / (a0 + 6.0 * a1)).abs() < 1e-12,
        "{share}"
    );
    assert!((thickest - 12.0).abs() < 1e-12);
    state.ice_m.fill(0.0);
    assert_eq!(state.thick_ice(&grid, 10.0), (0.0, 0.0));
}

#[test]
fn the_new_ice_of_the_leads_conducts_the_mean_flux_of_its_thicknesses() {
    use isotherm_sim::preview::lead_share;
    // The mean over h in [0, h0] of k / (k + c), with k = k_i / h, is
    // the mean of 1 / (1 + x h / h0).
    for x in [0.0, 1e-6, 0.5, 3.7, 20.0] {
        let n = 100_000;
        let mean = (0..n)
            .map(|j| 1.0 / (1.0 + x * (j as f64 + 0.5) / n as f64))
            .sum::<f64>()
            / n as f64;
        assert!((lead_share(x) - mean).abs() < 1e-8, "{x}");
        // Thin ice conducts more than a slab of the thickness h0.
        assert!(lead_share(x) >= 1.0 / (1.0 + x));
    }
}

#[test]
fn each_band_of_land_below_the_melting_point_starts_under_ice() {
    let world = land();
    let grid = Grid::new(8);
    let setup = Setup::new(&world, &grid, Params::earth());
    let state = setup.initial_state(&grid);
    let p = &setup.params;
    let bands = isotherm_sim::model::SNOW_BANDS;
    let (mut cold, mut warm) = (0, 0);
    for i in 0..grid.len() {
        for k in 0..bands {
            let dz = setup.band_height_m[i][k] - setup.height_m[i];
            let t = state.ground[i] - setup.lapse * dz;
            let snow = state.snow[i * bands + k];
            if t < p.melting_k {
                assert_eq!(snow, p.start_land_ice_kg, "cell {i} band {k}");
                cold += 1;
            } else {
                assert_eq!(snow, 0.0, "cell {i} band {k}");
                warm += 1;
            }
        }
    }
    assert!(cold > 0 && warm > 0, "{cold} cold, {warm} warm");
}

/// A run of a world of land whose bands all hold `snow_kg` over ground at
/// `ground_k`, before and after one step.
fn one_step_under(
    snow_kg: f64,
    ground_k: Option<f64>,
) -> (isotherm_sim::RunState, isotherm_sim::RunState) {
    let world = land();
    let mut start = Model::new(&world, 8).snapshot();
    start.snow_kg.fill(snow_kg);
    if let Some(t) = ground_k {
        start.ground_k.fill(t);
    }
    let mut model = Model::restore(&world, start.clone()).unwrap();
    model.step();
    (start, model.snapshot())
}

#[test]
fn the_ground_under_ice_stays_at_the_melting_point_and_its_surplus_melts_the_ice() {
    let p = Params::earth();
    let ice = 5000.0;
    // Ground 10 K above the melting point: the ice takes the surplus of
    // its cover, 0.95, and the ground keeps the rest.
    let (_, after) = one_step_under(ice, Some(p.melting_k + 10.0));
    let (_, bare) = one_step_under(0.0, Some(p.melting_k + 10.0));
    let mut melted = 0;
    let bands = isotherm_sim::model::SNOW_BANDS;
    for (i, &tg) in after.ground_k.iter().enumerate() {
        let snow = &after.snow_kg[i * bands..(i + 1) * bands];
        assert!(tg < p.melting_k + 2.0, "cell {i}: {tg}");
        if snow.iter().any(|&s| s < ice) {
            melted += 1;
        }
    }
    assert!(melted > 0, "no ice melted");
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    assert!(mean(&bare.ground_k) > mean(&after.ground_k) + 5.0);
}

#[test]
fn ice_does_not_melt_by_its_degree_days_and_flows_away_above_its_most() {
    let p = Params::earth();
    let bands = isotherm_sim::model::SNOW_BANDS;
    // Ice melts only by the surplus of a ground at the melting point, so a
    // cell whose ground stays below it keeps its ice and its new snow.
    let (start, after) = one_step_under(p.max_snow_kg + 1.0, None);
    let mut kept = 0;
    for (i, &tg) in after.ground_k.iter().enumerate() {
        if tg < p.melting_k - 1e-9 && start.ground_k[i] < p.melting_k {
            for k in 0..bands {
                assert!(
                    after.snow_kg[i * bands + k] >= p.max_snow_kg + 1.0,
                    "cell {i}"
                );
            }
            kept += 1;
        }
    }
    assert!(kept > 0);
    // Ice above the most that a band keeps flows away.
    let (_, full) = one_step_under(p.max_land_ice_kg + 500.0, None);
    assert!(full.snow_kg.iter().all(|&s| s <= p.max_land_ice_kg));
}
