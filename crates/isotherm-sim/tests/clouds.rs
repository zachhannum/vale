//! The cloud radiative effects of the Earth preset against CERES EBAF,
//! Loeb et al. (2018), Table 3: an all-sky albedo of 0.291, a clear-sky
//! albedo of 0.154, a shortwave cloud effect of −46.7 W/m², a longwave
//! cloud effect of 28.0 W/m², and an OLR of 240.1 W/m² with the clouds and
//! 268.1 W/m² without.

use isotherm_sim::observations::Reference;
use isotherm_sim::{Model, STEPS_PER_YEAR, TopFluxes};

/// The yearly means of the fluxes at the top of the atmosphere after
/// `spin_up` years, with the clouds of the model and with the monthly cloud
/// cover of ERA5.
fn yearly_fluxes(face_size: usize, spin_up: u64) -> (TopFluxes, TopFluxes) {
    let world = isotherm_import::earth().unwrap();
    let reference = Reference::earth(face_size).unwrap();
    let era5 = reference.field("cloud_cover").unwrap();
    let mut model = Model::new(&world, face_size);
    model.run(spin_up * u64::from(STEPS_PER_YEAR));
    let (mut sum, mut observed) = (TopFluxes::default(), TopFluxes::default());
    let k = 1.0 / f64::from(STEPS_PER_YEAR);
    for _ in 0..STEPS_PER_YEAR {
        let month = model.month();
        model.step();
        sum.add(&model.top_fluxes(), k);
        // Cells with no data take the cloud of the model.
        let cloud: Vec<f64> = era5.planes[month]
            .iter()
            .zip(model.cloud_cover())
            .map(|(&c, &m)| if c.is_nan() { m } else { f64::from(c) })
            .collect();
        observed.add(&model.top_fluxes_with(&cloud), k);
    }
    (sum, observed)
}

fn print(f: &TopFluxes) {
    println!("insolation        {:7.1} W/m²", f.insolation);
    println!("cloud cover       {:7.3}", f.cloud);
    println!("albedo            {:7.3}   (CERES 0.291)", f.albedo());
    println!("clear-sky albedo  {:7.3}   (CERES 0.154)", f.clear_albedo());
    println!(
        "absorbed          {:7.1} W/m² (CERES 240.9)",
        f.insolation - f.reflected
    );
    println!("OLR               {:7.1} W/m² (CERES 240.1)", f.olr);
    println!("clear-sky OLR     {:7.1} W/m² (CERES 268.1)", f.olr_clear);
    println!(
        "shortwave effect  {:7.1} W/m² (CERES −46.7)",
        f.shortwave_effect()
    );
    println!(
        "longwave effect   {:7.1} W/m² (CERES 28.0)",
        f.longwave_effect()
    );
    println!(
        "net effect        {:7.1} W/m² (CERES −18.7)",
        f.shortwave_effect() + f.longwave_effect()
    );
}

#[test]
fn the_cloud_radiative_effects_of_the_earth_are_near_ceres() {
    let (f, _) = yearly_fluxes(32, 12);
    print(&f);
    // Stephens et al. (2012), Fig. 1 and Table 1, give ±4 W/m² for the
    // longwave effect and about ±3 W/m² for the shortwave effect. The
    // ranges here are wider, by the error of the cloud cover of the model.
    let sw = f.shortwave_effect();
    let lw = f.longwave_effect();
    assert!(
        (-55.0..=-39.0).contains(&sw),
        "shortwave effect {sw:.1} W/m²"
    );
    assert!((21.0..=35.0).contains(&lw), "longwave effect {lw:.1} W/m²");
    let clear = f.clear_albedo();
    assert!(
        (0.13..=0.18).contains(&clear),
        "clear-sky albedo {clear:.3}"
    );
    let olr = f.olr_clear;
    assert!(
        (258.0..=278.0).contains(&olr),
        "clear-sky OLR {olr:.1} W/m²"
    );
}

#[test]
#[ignore = "manual"]
fn manual_cloud_radiative_effects_at_64() {
    let years = std::env::var("ISOTHERM_YEARS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let (model, era5) = yearly_fluxes(64, years);
    println!("With the clouds of the model:");
    print(&model);
    println!("With the clouds of ERA5:");
    print(&era5);
}

#[test]
#[ignore = "manual"]
fn manual_cloud_terms_by_latitude_at_64() {
    use isotherm_sim::model::saturation;
    use isotherm_sim::water::cloud_cover;
    let years = std::env::var("ISOTHERM_YEARS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::new(&world, 64);
    model.run(years * u64::from(STEPS_PER_YEAR));
    let reference = Reference::earth(64).unwrap();
    let era5 = reference.field("cloud_cover").unwrap().year();
    // The cloud, ERA5, the relative humidity after the rain, the cloud of
    // that humidity at w = 0, the cloud of the rain, and the weight.
    let mut sums = [[0.0; 6]; 9];
    for _ in 0..STEPS_PER_YEAR {
        model.step();
        let s = model.setup();
        let p = model.params();
        let ps = s.atmosphere.surface_pressure_pa;
        for i in 0..model.grid().len() {
            if era5[i].is_nan() {
                continue;
            }
            let lat = model.grid().lat_lon(i).0.to_degrees();
            let b = (((lat + 90.0) / 20.0) as usize).min(8);
            let ta = model.state().temperature[i] - s.lapse * s.height_m[i];
            let rh = model.water().humidity[i] / saturation(ta, ps).0;
            let rain = model.precipitation_mm_day()[i] / 86_400.0;
            let a = model.grid().area(i);
            let row = &mut sums[b];
            row[0] += a * model.cloud_cover()[i];
            row[1] += a * f64::from(era5[i]);
            row[2] += a * rh;
            row[3] += a * cloud_cover(p, rh, 0.0, 0.0);
            row[4] += a * cloud_cover(p, 0.0, 0.0, rain);
            row[5] += a;
        }
    }
    println!("band       cloud  ERA5  RH    c_RH  c_rain");
    for (b, r) in sums.iter().enumerate() {
        let w = r[5];
        println!(
            "{:+4}..{:+4} {:.2}  {:.2}  {:.2}  {:.2}  {:.2}",
            -90 + 20 * b as i32,
            -70 + 20 * b as i32,
            r[0] / w,
            r[1] / w,
            r[2] / w,
            r[3] / w,
            r[4] / w
        );
    }
}
