//! Values that the app derives from the outputs of a run: the relative
//! humidity, the dew point, the wet-bulb temperature, and the aridity
//! index. `docs/isotherm/SCIENCE.md` gives the sources under "Derived
//! values".

use crate::model::saturation;

/// The relative humidity, from 0 to 1, of the air at `t_c`, in °C, with
/// the specific humidity `q_g_kg`, in g/kg, at the pressure `pressure_pa`.
pub fn relative_humidity(q_g_kg: f64, t_c: f64, pressure_pa: f64) -> f64 {
    let (qs, _) = saturation(t_c + 273.15, pressure_pa);
    (q_g_kg / 1000.0 / qs).clamp(0.0, 1.0)
}

/// The dew point of air with the specific humidity `q_g_kg`, in g/kg, at
/// the pressure `pressure_pa`, in °C: the inverse of the saturation vapor
/// pressure of Bolton (1980).
pub fn dew_point_c(q_g_kg: f64, pressure_pa: f64) -> f64 {
    let q = q_g_kg / 1000.0;
    let e = (q * pressure_pa / (0.622 + 0.378 * q)).max(1e-6);
    let x = (e / 611.2).ln();
    243.5 * x / (17.67 - x)
}

/// The wet-bulb temperature of air at `t_c`, in °C, with the relative
/// humidity `rh` from 0 to 1, in °C, after Stull (2011). The fit holds for
/// a relative humidity from 5 % to 99 % and a temperature from −20 °C to
/// 50 °C, at the pressure of sea level.
pub fn wet_bulb_c(t_c: f64, rh: f64) -> f64 {
    let rh = (rh * 100.0).clamp(0.0, 100.0);
    t_c * (0.151_977 * (rh + 8.313_659).sqrt()).atan() + (t_c + rh).atan() - (rh - 1.676_331).atan()
        + 0.003_918_38 * rh.powf(1.5) * (0.023_101 * rh).atan()
        - 4.686_035
}

/// The share of a day in daylight at the latitude `lat_rad` with the
/// declination of the star `declination_rad`.
pub fn daylight_share(lat_rad: f64, declination_rad: f64) -> f64 {
    let h0 = (-lat_rad.tan() * declination_rad.tan())
        .clamp(-1.0, 1.0)
        .acos();
    h0 / std::f64::consts::PI
}

/// The potential evapotranspiration of each month, in mm, after
/// Thornthwaite (1948), from the mean temperature of each month `t_c`, in
/// °C, the share of each day in daylight, and the days of a month. Above
/// 26.5 °C, the rate follows Willmott, Rowe, and Mintz (1985).
pub fn thornthwaite_mm(t_c: &[f64; 12], daylight: &[f64; 12], month_days: f64) -> [f64; 12] {
    let heat: f64 = t_c.iter().map(|&t| (t.max(0.0) / 5.0).powf(1.514)).sum();
    let a = 6.75e-7 * heat.powi(3) - 7.71e-5 * heat.powi(2) + 1.792e-2 * heat + 0.492_39;
    std::array::from_fn(|m| {
        let t = t_c[m];
        let unadjusted = if t <= 0.0 || heat <= 0.0 {
            0.0
        } else if t < 26.5 {
            16.0 * (10.0 * t / heat).powf(a)
        } else {
            -415.85 + 32.24 * t - 0.43 * t * t
        };
        unadjusted * (24.0 * daylight[m] / 12.0) * (month_days / 30.0)
    })
}

/// The aridity index of the United Nations Environment Programme (1992):
/// the yearly precipitation over the yearly potential evapotranspiration.
/// Below 0.05 is hyper-arid, below 0.2 arid, below 0.5 semi-arid, below
/// 0.65 dry sub-humid, and above humid. `None` where the potential
/// evapotranspiration is 0.
pub fn aridity_index(precipitation_mm: f64, pet_mm: f64) -> Option<f64> {
    (pet_mm > 0.0).then(|| precipitation_mm / pet_mm)
}

#[cfg(test)]
mod tests {
    use super::*;

    const P0: f64 = 101_325.0;

    #[test]
    fn the_dew_point_of_saturated_air_is_its_temperature() {
        for t in [-10.0, 0.0, 15.0, 30.0] {
            let (qs, _) = saturation(t + 273.15, P0);
            assert!((dew_point_c(qs * 1000.0, P0) - t).abs() < 1e-9, "{t}");
            assert!((relative_humidity(qs * 1000.0, t, P0) - 1.0).abs() < 1e-12);
        }
        let (qs, _) = saturation(293.15, P0);
        assert!(dew_point_c(qs * 500.0, P0) < 10.0);
    }

    #[test]
    fn the_wet_bulb_matches_the_example_of_stull() {
        // Stull (2011) gives 13.7 °C at 20 °C and 50 %.
        assert!((wet_bulb_c(20.0, 0.5) - 13.7).abs() < 0.05);
        assert!((wet_bulb_c(25.0, 0.99) - 25.0).abs() < 0.3);
    }

    #[test]
    fn a_warm_month_has_more_evapotranspiration_and_frost_has_none() {
        let t = [
            -5.0, -2.0, 3.0, 9.0, 14.0, 18.0, 21.0, 20.0, 16.0, 10.0, 4.0, -2.0,
        ];
        let pet = thornthwaite_mm(&t, &[0.5; 12], 30.0);
        assert_eq!(pet[0], 0.0);
        assert!(pet[6] > pet[3] && pet[3] > pet[2]);
        // A temperate summer month gives roughly 100 to 140 mm.
        assert!(pet[6] > 90.0 && pet[6] < 150.0, "{pet:?}");
        let hot = thornthwaite_mm(&[30.0; 12], &[0.5; 12], 30.0);
        assert!(hot[0] > 150.0, "{hot:?}");
        let a = aridity_index(300.0, pet.iter().sum()).unwrap();
        assert!(a > 0.2 && a < 0.65, "{a}");
        assert_eq!(aridity_index(100.0, 0.0), None);
    }

    #[test]
    fn the_daylight_of_the_equinox_is_half_a_day() {
        assert!((daylight_share(0.8, 0.0) - 0.5).abs() < 1e-12);
        assert_eq!(daylight_share(1.5, 0.4), 1.0);
    }
}
