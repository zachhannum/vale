//! The shortwave of Lacis and Hansen (1974): the water vapor.

use isotherm_sim::atmos::radiation::{self, water_absorption};
use isotherm_sim::atmos::{CP, Physics};

const G: f64 = 9.81;

/// 40 layers, geometric in pressure from 50 Pa to the ground, under a layer
/// from 0 to 50 Pa, with the temperature of the US standard atmosphere.
fn column() -> (Vec<f64>, Vec<f64>) {
    let n = 40;
    let mut p_half = vec![0.0];
    for i in 0..n {
        let f = f64::from(i) / f64::from(n - 1);
        p_half.push(50.0 * (101_325.0_f64 / 50.0).powf(f));
    }
    let t: Vec<f64> = (0..n as usize)
        .map(|k| {
            let p = 0.5 * (p_half[k] + p_half[k + 1]);
            let z = 7000.0 * (101_325.0 / p.max(1.0)).ln();
            if z < 11e3 {
                288.15 - 6.5e-3 * z
            } else if z < 20e3 {
                216.65
            } else if z < 32e3 {
                216.65 + 1e-3 * (z - 20e3)
            } else {
                (228.65 + 2.8e-3 * (z - 32e3)).min(270.0)
            }
        })
        .collect();
    (p_half, t)
}

/// A column of `total` kg/m² of water: the humidity falls with `(p/p0)^3`
/// under 200 hPa and is 3 mg/kg above.
fn setup(total: f64) -> (Physics, Vec<f64>, Vec<f64>, Vec<f64>) {
    let (p_half, t) = column();
    let n = p_half.len() - 1;
    let raw: Vec<f64> = (0..n)
        .map(|k| {
            let p = 0.5 * (p_half[k] + p_half[k + 1]);
            if p > 20_000.0 {
                (p / 101_325.0).powi(3)
            } else {
                0.0
            }
        })
        .collect();
    let w: f64 = (0..n)
        .map(|k| raw[k] * (p_half[k + 1] - p_half[k]) / G)
        .sum();
    let q = raw.iter().map(|r| r * total / w + 3e-6).collect();
    (Physics::earth(), p_half, t, q)
}

#[test]
fn the_water_absorption_matches_lacis_and_hansen() {
    let near = |a: f64, b: f64| (a - b).abs() < 1e-4 * b;
    for (y, a) in [(0.1, 0.046697030), (1.0, 0.099172466), (2.5, 0.128494181)] {
        assert!(near(water_absorption(y), a), "{y}: {}", water_absorption(y));
    }
}

#[test]
fn the_clear_earth_column_absorbs_the_light_of_the_water_vapor_only() {
    let (phys, p_half, t, q) = setup(25.0);
    let n = q.len();
    let v = isotherm_world::black_body_fraction(isotherm_world::VISIBLE_EDGE_M, 5772.0);
    let s = [340.0 * v, 340.0 * (1.0 - v)];
    let mut h = vec![0.0; n];
    let out = radiation::shortwave(&phys, &p_half, &q, &t, &vec![0.0; n], 0.0, s, 0.5, &mut h);
    println!(
        "clear-sky absorption of the Earth column {:.1} W/m2",
        out.air
    );
    assert!((40.0..75.0).contains(&out.air), "{}", out.air);
    // The visible band has no clear-air absorber: the ground gets the light
    // that the air does not reflect.
    assert!((out.down_surface[0] - s[0] * (1.0 - out.reflectance[0])).abs() < 1e-9 * s[0]);
}

#[test]
fn the_shortwave_closes_with_and_without_cloud() {
    let (phys, p_half, t, q) = setup(25.0);
    let n = q.len();
    let s = [700.0, 450.0];
    for cloudy in [false, true] {
        let cloud: Vec<f64> = (0..n)
            .map(|k| {
                if cloudy && (28..32).contains(&k) {
                    0.5
                } else {
                    0.0
                }
            })
            .collect();
        let cover = if cloudy { 0.5 } else { 0.0 };
        let mut h = vec![0.0; n];
        let out = radiation::shortwave(&phys, &p_half, &q, &t, &cloud, cover, s, 0.5, &mut h);
        let levels: f64 = (0..n)
            .map(|k| h[k] * CP * (p_half[k + 1] - p_half[k]) / G)
            .sum();
        assert!(
            (levels - out.air).abs() < 1e-9 * out.air,
            "{levels} {}",
            out.air
        );
        let total: f64 = (0..2)
            .map(|b| s[b] * out.reflectance[b] + out.down_surface[b])
            .sum::<f64>()
            + out.air;
        assert!((total - 1150.0).abs() < 1e-9 * 1150.0, "{total}");
    }
}
