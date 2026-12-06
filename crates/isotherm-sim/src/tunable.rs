//! The constants that an experiment can change, each with the range of its
//! source. `docs/isotherm/SCIENCE.md` gives the source of each range.

use crate::model::{Params, cloud_reflectance};

/// A constant of [`Params`] that an experiment can change.
pub struct Tunable {
    /// The name of the field of [`Params`].
    pub name: &'static str,
    /// The smallest value of the range.
    pub min: f64,
    /// The largest value of the range.
    pub max: f64,
    /// True if no source gives the range, and the range is that of the
    /// experiments.
    pub tuned: bool,
    pub get: fn(&Params) -> f64,
    pub set: fn(&mut Params, f64),
}

macro_rules! tunable {
    ($name:ident, $min:expr, $max:expr, $tuned:expr) => {
        Tunable {
            name: stringify!($name),
            min: $min,
            max: $max,
            tuned: $tuned,
            get: |p| p.$name,
            set: |p, v| p.$name = v,
        }
    };
}

const SOURCE: bool = false;
const TUNED: bool = true;

/// The constants that an experiment can change.
pub const TUNABLES: &[Tunable] = &[
    // Sources with a range.
    tunable!(rain_spread, 0.15, 0.3, SOURCE),
    tunable!(ocean_deep_m, 150.0, 350.0, SOURCE),
    tunable!(exchange, 0.9e-3, 1.5e-3, TUNED),
    // The eddy closure of the zonal model.
    tunable!(eddy_factor, 1.5, 4.5, TUNED),
    tunable!(smooth_width, 0.7, 2.1, TUNED),
    tunable!(break_distance, 2.0, 5.0, TUNED),
    // The energy balance and the ocean.
    tunable!(d0, 0.6e6, 1.2e6, TUNED),
    tunable!(eddy_exponent, 2.0, 3.0, TUNED),
    tunable!(reference_gradient, 4.0e-6, 9.0e-6, TUNED),
    tunable!(ocean_diffusivity, 1.3e3, 5.2e3, TUNED),
    tunable!(current_heat, 0.5, 1.0, TUNED),
    tunable!(air_absorption, 0.2, 0.3, TUNED),
    tunable!(max_ice_fraction, 0.8, 0.95, TUNED),
    // The water cycle and the clouds.
    tunable!(relative_humidity, 0.7, 0.9, TUNED),
    tunable!(humidity_depth_m, 1500.0, 2500.0, TUNED),
    tunable!(transport_depth_m, 500.0, 3000.0, TUNED),
    tunable!(rain_humidity, 0.7, 1.0, TUNED),
    tunable!(rain_max_humidity, 0.8, 1.0, TUNED),
    tunable!(rain_lift_m, 0.0, 1000.0, TUNED),
    tunable!(priestley_taylor, 1.0, 3.0, TUNED),
    tunable!(convergence_factor, 0.1, 1.5, TUNED),
    tunable!(drizzle_rate, 0.0, 1.0 / (20.0 * 86_400.0), TUNED),
    tunable!(orographic, 0.5, 1.5, TUNED),
    tunable!(cloud_humidity, 0.15, 0.35, TUNED),
    tunable!(mean_cloud, 0.5, 0.7, TUNED),
    tunable!(cloud_tau, 0.15, 0.3, TUNED),
];

/// The tunable constant `name`.
pub fn tunable(name: &str) -> Option<&'static Tunable> {
    TUNABLES.iter().find(|t| t.name == name)
}

/// The constants that set the reflection of the air.
const REFLECTION: [&str; 4] = [
    "clear_reflectance",
    "mean_cloud",
    "cloud_optical_depth",
    "cloud_asymmetry",
];

/// Reads `NAME=VALUE`.
pub fn parse_setting(text: &str) -> Result<(String, f64), String> {
    let (name, value) = text
        .split_once('=')
        .ok_or_else(|| format!("{text}: write a constant as NAME=VALUE"))?;
    let value: f64 = value.trim().parse().map_err(|e| format!("{text}: {e}"))?;
    Ok((name.trim().to_owned(), value))
}

impl Params {
    /// These constants with the values of `settings`. Fails for a name that
    /// is not in [`TUNABLES`] and for a value outside the range of its
    /// constant.
    pub fn with_settings(mut self, settings: &[(String, f64)]) -> Result<Params, String> {
        for (name, value) in settings {
            let t = tunable(name).ok_or_else(|| {
                let names: Vec<&str> = TUNABLES.iter().map(|t| t.name).collect();
                format!(
                    "{name} is not a constant of the experiments; use one of {}",
                    names.join(", ")
                )
            })?;
            if !value.is_finite() || *value < t.min || *value > t.max {
                return Err(format!(
                    "{name} = {value} is outside its range, {} to {}",
                    t.min, t.max
                ));
            }
            (t.set)(&mut self, *value);
        }
        if settings
            .iter()
            .any(|(n, _)| REFLECTION.contains(&n.as_str()))
        {
            self.air_reflectance = self.clear_reflectance
                + self.mean_cloud
                    * cloud_reflectance(self.cloud_optical_depth, self.cloud_asymmetry);
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_default_is_inside_its_range() {
        let earth = Params::earth();
        for t in TUNABLES {
            let v = (t.get)(&earth);
            assert!(
                (t.min..=t.max).contains(&v),
                "{} = {v} is outside {} to {}",
                t.name,
                t.min,
                t.max
            );
        }
    }

    #[test]
    fn names_are_unique() {
        for (i, t) in TUNABLES.iter().enumerate() {
            assert!(
                TUNABLES[i + 1..].iter().all(|u| u.name != t.name),
                "{}",
                t.name
            );
        }
    }

    #[test]
    fn a_setting_changes_only_its_constant() {
        let t = &TUNABLES[0];
        let value = 0.5 * (t.min + t.max);
        let set = Params::earth()
            .with_settings(&[(t.name.to_owned(), value)])
            .unwrap();
        assert_eq!((t.get)(&set), value);
        let mut back = set.clone();
        (t.set)(&mut back, (t.get)(&Params::earth()));
        assert_eq!(back, Params::earth());
    }

    #[test]
    fn no_settings_keep_the_earth() {
        assert_eq!(Params::earth().with_settings(&[]).unwrap(), Params::earth());
    }

    #[test]
    fn a_value_outside_the_range_or_an_unknown_name_fails() {
        let t = &TUNABLES[0];
        let low = Params::earth().with_settings(&[(t.name.to_owned(), t.min - 1.0)]);
        assert!(low.unwrap_err().contains("outside its range"));
        let unknown = Params::earth().with_settings(&[("lapse_k_per_m".to_owned(), 0.0)]);
        assert!(unknown.unwrap_err().contains("not a constant"));
    }

    #[test]
    fn parses_a_setting() {
        assert_eq!(
            parse_setting("rain_spread=0.2").unwrap(),
            ("rain_spread".to_owned(), 0.2)
        );
        assert!(parse_setting("rain_spread").is_err());
        assert!(parse_setting("rain_spread=wet").is_err());
    }
}
