//! Monthly global means of the Earth preset at 32 with core 16, for the
//! cold drift. `DRIFT_CLOUDS=0` switches the clouds off.

use isotherm_sim::{Model, Params, STEPS_PER_MONTH};

#[test]
#[ignore = "manual: 24 months of the coupled model at 32"]
fn manual_monthly_means_of_the_earth() {
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::with_core(&world, 32, Params::earth(), 16);
    if std::env::var("DRIFT_CLOUDS").as_deref() == Ok("0") {
        model.atmosphere_mut().phys.clouds = false;
    }
    let n = model.grid().len();
    let sphere = 4.0 * std::f64::consts::PI;
    let km2 = 6.371e6_f64.powi(2) / 1e12;
    let mut t2 = vec![0.0; n];
    println!("month t2m_C insol absSW olr albedo cloud iceN_Mkm2 iceS_Mkm2 snow_land precip_mmday");
    for month in 0..24 {
        let (mut ins, mut abs, mut olr, mut cl, mut pr, mut tm) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        let k = f64::from(STEPS_PER_MONTH);
        for _ in 0..STEPS_PER_MONTH {
            let before = model.ledger().year_energy[0];
            model.step();
            let after = model.ledger().year_energy[0];
            abs += (if after >= before {
                after - before
            } else {
                after
            }) / k;
            olr += model.mean_olr() / k;
            let core = model.atmosphere().core_grid();
            let b = model.blocks();
            let mut s = 0.0;
            for c in 0..core.len() {
                s += core.area(c) * (b.insolation[2 * c] + b.insolation[2 * c + 1]);
            }
            ins += s / sphere / k;
            cl += model.global_mean(model.cloud_cover()) / k;
            pr += model.global_mean(model.precipitation_mm_day()) / k;
            model.surface_temperature_c(&mut t2);
            tm += model.global_mean(&t2) / k;
        }
        let (mut north, mut south, mut snow, mut land_area) = (0.0, 0.0, 0.0, 0.0);
        let mut cover = vec![0.0; n];
        model.ice_cover(&mut cover);
        for i in 0..n {
            let a = model.grid().area(i) * km2;
            if model.land()[i] {
                snow += a * cover[i];
                land_area += a;
            } else {
                let ice = a * model.ice_fraction()[i];
                if model.grid().center(i)[2] >= 0.0 {
                    north += ice;
                } else {
                    south += ice;
                }
            }
        }
        println!(
            "{:2} {tm:7.2} {ins:7.1} {abs:7.1} {olr:7.1} {:6.3} {cl:5.3} {north:6.2} {south:6.2} {:5.3} {pr:5.2}",
            month + 1,
            1.0 - abs / ins,
            snow / land_area
        );
    }
}
