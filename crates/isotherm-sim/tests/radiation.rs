//! The radiation of the SD model: the window band of the longwave, the
//! clouds, and the radiation of a year against CERES.

use isotherm_sim::model::{cloud_reflectance, saturation};
use isotherm_sim::observations::{CERES, radiation_checks};
use isotherm_sim::preview::infrared_humidity;
use isotherm_sim::{Grid, Model, Params, Radiation, STEPS_PER_YEAR, Setup};
use isotherm_world::{Planet, World};

fn ocean() -> World {
    let mut world = World::flat("Ocean", Planet::earth(), 16);
    world.terrain.sea_level_m = 100.0;
    world
}

fn setup() -> Setup {
    Setup::new(&ocean(), &Grid::new(8), Params::earth())
}

#[test]
fn the_derivative_of_the_outgoing_infrared_matches_its_slope() {
    let s = setup();
    for ts in [230.0, 260.0, 288.0, 305.0] {
        for cloud in [0.0, 0.4, 1.0] {
            let h = 1e-3;
            let slope = (s.cloudy_olr(ts + h, cloud).0 - s.cloudy_olr(ts - h, cloud).0) / (2.0 * h);
            let (_, d) = s.cloudy_olr(ts, cloud);
            assert!(
                (d - slope).abs() < 1e-5 * slope.abs(),
                "{ts} {cloud}: {d} {slope}"
            );
        }
    }
}

#[test]
fn drier_air_lets_more_infrared_out_at_the_same_temperature() {
    let s = setup();
    let (dry, wet) = (s.longwave_at(0.4), s.longwave_at(0.8));
    assert_eq!(s.params.relative_humidity, 0.8);
    for ts in [260.0, 288.0, 300.0] {
        for cloud in [0.0, 0.5] {
            assert!(dry.cloudy_olr(ts, cloud).0 > wet.cloudy_olr(ts, cloud).0 + 1.0);
            assert_eq!(wet.cloudy_olr(ts, cloud).0, s.cloudy_olr(ts, cloud).0);
            // The derivative keeps the humidity of the cell, not its
            // relative humidity. The window band takes `e = RH e_s`, which
            // keeps `e` at a fixed `q` only to within `(1 − ε) e_s / p`.
            let ps = s.atmosphere.surface_pressure_pa;
            let q = 0.8 * saturation(ts, ps).0;
            let olr = |t: f64| {
                s.longwave_at(q / saturation(t, ps).0)
                    .cloudy_olr(t, cloud)
                    .0
            };
            let h = 1e-3;
            let slope = (olr(ts + h) - olr(ts - h)) / (2.0 * h);
            let d = wet.cloudy_olr(ts, cloud).1;
            assert!((d - slope).abs() < 0.01 * slope.abs(), "{d} {slope}");
        }
        assert!(dry.gray_tau(ts, 0.0).0 < wet.gray_tau(ts, 0.0).0);
        assert!(dry.window_tau(ts).0 < wet.window_tau(ts).0);
        assert!(dry.through(ts, 0.0) > wet.through(ts, 0.0));
        // The latent heat of the ground keeps the humidity of tier 1.
        let flux = |lw| s.ground_flux_at(lw, ts + 5.0, ts, 1.0, 0.0).0;
        let infrared = |lw: &isotherm_sim::setup::Longwave| {
            (1.0 - lw.through(ts, 0.0)) * 5.670374e-8 * ((ts + 5.0).powi(4) - ts.powi(4))
        };
        let latent = |lw| flux(lw) - infrared(lw);
        assert!((latent(&dry) - latent(&wet)).abs() < 1e-9);
    }
}

#[test]
fn the_window_band_takes_the_planck_share_between_its_edges() {
    let s = setup();
    let (f, df) = s.window_share(288.0);
    // The emission of a body at 288 K between 8 and 12 µm.
    assert!((f - 0.255).abs() < 0.005, "{f}");
    let h = 1e-3;
    let slope = (s.window_share(288.0 + h).0 - s.window_share(288.0 - h).0) / (2.0 * h);
    assert!((df - slope).abs() < 1e-6, "{df} {slope}");
}

#[test]
fn the_window_band_holds_the_ozone_and_a_continuum_that_grows_with_the_vapor() {
    let s = setup();
    let p = &s.params;
    let (cold, _) = s.window_tau(200.0);
    assert!((cold - p.ozone_tau).abs() < 1e-3, "{cold}");
    let (warm, dwarm) = s.window_tau(300.0);
    let (cool, _) = s.window_tau(280.0);
    assert!(warm > cool && cool > cold);
    let h = 1e-3;
    let slope = (s.window_tau(300.0 + h).0 - s.window_tau(300.0 - h).0) / (2.0 * h);
    assert!((dwarm - slope).abs() < 1e-6, "{dwarm} {slope}");
}

#[test]
fn clouds_close_the_window_of_the_surface() {
    let s = setup();
    let open = s.window(300.0, 290.0, 0.0).0;
    let half = s.window(300.0, 290.0, 0.5).0;
    let closed = s.window(300.0, 290.0, 1.0).0;
    assert!(open > half && half > closed && closed > 0.0);
    let (tau, _) = s.gray_tau(290.0, 1.0);
    let (fw, _) = s.window_share(290.0);
    assert!((s.through(290.0, 1.0) - (1.0 - fw) * (-1.66 * tau).exp()).abs() < 1e-12);
}

#[test]
fn a_cloud_warms_a_warm_surface_more_than_a_cold_one() {
    let s = setup();
    let effect = |ts: f64| s.cloudy_olr(ts, 0.0).0 - s.cloudy_olr(ts, 1.0).0;
    assert!(effect(300.0) > effect(250.0) && effect(250.0) > 0.0);
}

#[test]
fn the_clouds_reflect_the_light_of_the_mean_optical_depth_of_isccp() {
    let p = Params::earth();
    let r = cloud_reflectance(p.cloud_optical_depth, p.cloud_asymmetry);
    assert!((r - 0.294).abs() < 1e-3, "{r}");
    let per_cloud = (p.air_reflectance - p.clear_reflectance) / p.mean_cloud;
    assert!((per_cloud - r).abs() < 1e-12);
    assert!(cloud_reflectance(10.0, 0.85) > r && cloud_reflectance(0.0, 0.85) == 0.0);
}

#[test]
fn a_year_gives_the_radiation_at_the_top_of_the_atmosphere() {
    let mut model = Model::new(&ocean(), 8);
    model.run(u64::from(STEPS_PER_YEAR) - 1);
    assert_eq!(model.ledger().clear.radiation, None);
    model.run(1);
    let r = model.ledger().clear.radiation.expect("a year");
    let year = model.years()[0];
    assert_eq!(r.absorbed_w, year.absorbed_w);
    assert_eq!(r.outgoing_w, year.outgoing_w);
    assert!(r.incoming_w > 300.0 && r.incoming_w < 400.0, "{r:?}");
    assert!(r.longwave_effect_w() > 0.0, "{r:?}");
    assert!(r.shortwave_effect_w() < 0.0, "{r:?}");
    assert!(r.clear_reflected_w() > 0.0, "{r:?}");
    assert_eq!(model.snapshot().clear.radiation, Some(r));
}

#[test]
fn the_radiation_checks_give_the_error_against_ceres() {
    assert!(radiation_checks(None).iter().all(|c| c.value.is_none()));
    let r = Radiation {
        incoming_w: 340.0,
        absorbed_w: 340.0 - CERES[1] + CERES[3],
        outgoing_w: CERES[0] - CERES[2],
        clear_absorbed_w: 340.0 - CERES[1],
        clear_outgoing_w: CERES[0] + 2.0,
    };
    let checks = radiation_checks(Some(r));
    let values: Vec<f64> = checks.iter().map(|c| c.value.unwrap()).collect();
    for (v, want) in values.iter().zip([2.0, 0.0, 2.0, 0.0]) {
        assert!((v - want).abs() < 1e-9, "{values:?}");
    }
}

#[test]
fn the_clear_sky_opens_the_window_of_the_surface() {
    let mut world = World::flat("Land", Planet::earth(), 16);
    world.terrain.sea_level_m = -100.0;
    let mut model = Model::new(&world, 8);
    model.run(10);
    // The clouds of a step come from the state at its start, so a copy
    // gives the clouds of the next step.
    let mut copy = Model::restore(&world, model.snapshot()).unwrap();
    copy.step();
    let (s, st, cloud) = (model.setup(), model.state(), copy.cloud_cover());
    let ps = s.atmosphere.surface_pressure_pa;
    assert!(model.land().iter().all(|&l| l));
    assert!(cloud.iter().any(|&c| c > 0.1), "{cloud:?}");
    let (mut clear, mut opened) = (0.0, 0.0);
    for (i, &c) in cloud.iter().enumerate() {
        let ts = st.temperature[i] - s.lapse * model.height_m()[i];
        let area = model.grid().area(i);
        let q = isotherm_sim::water::humidity_at_height(
            model.water().humidity[i],
            model.height_m()[i],
            s.humidity_scale_m,
        );
        let rh = infrared_humidity(q, ts, ps);
        let lw = s.longwave_at(rh);
        let open = s.window_at(&lw, st.ground[i], ts, 0.0).0;
        clear += (lw.cloudy_olr(ts, 0.0).0 + open) * area;
        opened += (open - s.window_at(&lw, st.ground[i], ts, c).0) * area;
    }
    let sphere = 4.0 * std::f64::consts::PI;
    let before = model.ledger().clear.sums[2];
    model.step();
    assert_eq!(model.cloud_cover(), copy.cloud_cover());
    let sum = (model.ledger().clear.sums[2] - before) * sphere;
    assert!(opened > 0.0, "{opened}");
    assert!((sum - clear).abs() < 1e-9 * clear, "{sum} {clear}");
}
