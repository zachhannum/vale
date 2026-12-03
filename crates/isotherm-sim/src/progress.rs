//! The yearly log of a run, the rule that stops a stable run, and the key
//! of the settings of a run.

use isotherm_fields::{Field, KEEP_YEARS, Means};
use isotherm_world::Planet;

/// The largest drift of the yearly global mean temperature of a stable run,
/// in K per year.
pub const STABLE_K: f64 = 0.02;
/// The number of the last years whose trend decides that a run is stable.
pub const STABLE_YEARS: usize = 8;

/// The fields of the result of a run: the mean of the last years of a
/// stable run, else the last finished year. `None` before the first year
/// ends.
pub fn result_fields(means: &Means, end: Option<RunEnd>) -> Option<Vec<Field>> {
    match end {
        Some(RunEnd::Stable) => means
            .mean_of_years(KEEP_YEARS)
            .or_else(|| means.last_year().map(<[Field]>::to_vec)),
        _ => means.last_year().map(<[Field]>::to_vec),
    }
}

/// The global means of one model year.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct YearSummary {
    /// The mean surface air temperature, in °C.
    pub mean_c: f64,
    /// The absorbed light of the star, in W/m².
    pub absorbed_w: f64,
    /// The outgoing infrared at the top of the atmosphere, in W/m².
    pub outgoing_w: f64,
}

/// Why a run stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunEnd {
    /// The yearly global mean temperature stopped changing.
    Stable,
    /// A value of the state is not finite or not physical.
    Failed,
}

impl RunEnd {
    /// The name of the end in the world file.
    pub fn key(self) -> &'static str {
        match self {
            RunEnd::Stable => "stable",
            RunEnd::Failed => "failed",
        }
    }

    pub fn from_key(key: &str) -> Option<RunEnd> {
        [RunEnd::Stable, RunEnd::Failed]
            .into_iter()
            .find(|e| e.key() == key)
    }
}

/// True when the trend of the last [`STABLE_YEARS`] yearly means is below
/// [`STABLE_K`] per year. The trend and not each change of a year decides,
/// because the yearly mean of the free core varies from year to year by
/// about 0.1 K.
pub fn is_stable(means: &[f64]) -> bool {
    trend(means).is_some_and(|slope| slope.abs() < STABLE_K)
}

/// The trend of the last [`STABLE_YEARS`] yearly means, the slope of their
/// least-squares line, in K per year. `None` before [`STABLE_YEARS`] years.
pub fn trend(means: &[f64]) -> Option<f64> {
    if means.len() < STABLE_YEARS {
        return None;
    }
    let last = &means[means.len() - STABLE_YEARS..];
    let n = STABLE_YEARS as f64;
    let t_mean = (n - 1.0) / 2.0;
    let y_mean = last.iter().sum::<f64>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (i, y) in last.iter().enumerate() {
        let dt = i as f64 - t_mean;
        sxy += dt * (y - y_mean);
        sxx += dt * dt;
    }
    Some(sxy / sxx)
}

/// The FNV-1a hash of the settings that a run depends on: the planet, the
/// sea level, the revision of the terrain, and the face size of the grid.
/// Two runs with the same key give the same result.
pub fn settings_key(
    planet: &Planet,
    sea_level_m: f64,
    terrain_revision: u64,
    face_size: usize,
) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    let mut add = |bytes: [u8; 8]| {
        for b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(PRIME);
        }
    };
    let numbers = [
        planet.radius_m,
        planet.gravity,
        planet.star.luminosity_w,
        planet.star.temperature_k,
        planet.star.mass_kg,
        planet.orbit.semi_major_m,
        planet.orbit.eccentricity,
        planet.orbit.perihelion_deg,
        planet.rotation.sidereal_day_s,
        planet.rotation.tilt_deg,
        planet.atmosphere.surface_pressure_pa,
        planet.atmosphere.co2_ppm,
        planet.atmosphere.ch4_ppm,
        planet.atmosphere.humidity.evaporation_factor(),
    ];
    for x in numbers {
        add(x.to_bits().to_le_bytes());
    }
    add((planet.moons.len() as u64).to_le_bytes());
    for moon in &planet.moons {
        add(moon.mass_kg.to_bits().to_le_bytes());
        add(moon.distance_m.to_bits().to_le_bytes());
    }
    add(sea_level_m.to_bits().to_le_bytes());
    add(terrain_revision.to_le_bytes());
    add((face_size as u64).to_le_bytes());
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_stable_when_the_trend_of_eight_years_is_small() {
        assert!(!is_stable(&[]));
        assert!(!is_stable(&[10.0; 7]));
        assert!(is_stable(&[10.0; 8]));
        // Noise of ±0.1 K around a flat mean is stable.
        let noisy = [5.0, 10.1, 9.9, 10.1, 9.9, 10.1, 9.9, 10.1, 9.9];
        assert!(is_stable(&noisy));
        // A drift of 0.03 K per year is not, even with changes below 0.05 K.
        let drift: Vec<f64> = (0..10).map(|i| 10.0 - 0.03 * i as f64).collect();
        assert!(!is_stable(&drift));
        let slow: Vec<f64> = (0..10).map(|i| 10.0 - 0.01 * i as f64).collect();
        assert!(is_stable(&slow));
    }

    #[test]
    fn the_trend_is_the_slope_of_the_last_eight_years() {
        assert_eq!(trend(&[10.0; 7]), None);
        let drift: Vec<f64> = (0..12).map(|i| 10.0 - 0.5 * i as f64).collect();
        assert!((trend(&drift).unwrap() + 0.5).abs() < 1e-12);
    }

    #[test]
    fn run_end_keys_round_trip() {
        for end in [RunEnd::Stable, RunEnd::Failed] {
            assert_eq!(RunEnd::from_key(end.key()), Some(end));
        }
        assert_eq!(RunEnd::from_key("running"), None);
    }

    #[test]
    fn the_settings_key_changes_with_each_setting() {
        let earth = Planet::earth();
        let key = |p: &Planet| settings_key(p, 0.0, 1, 32);
        assert_eq!(key(&earth), key(&Planet::earth()));
        let base = key(&earth);
        let edits: [fn(&mut Planet); 10] = [
            |p| p.radius_m += 1.0,
            |p| p.star.luminosity_w *= 1.01,
            |p| p.orbit.eccentricity = 0.1,
            |p| p.orbit.perihelion_deg = 10.0,
            |p| p.rotation.tilt_deg = 30.0,
            |p| p.atmosphere.co2_ppm = 400.0,
            |p| p.atmosphere.ch4_ppm = 1.0,
            |p| p.atmosphere.humidity = isotherm_world::Humidity::Drier,
            |p| p.atmosphere.humidity = isotherm_world::Humidity::Wetter,
            |p| p.moons.clear(),
        ];
        for edit in edits {
            let mut planet = earth.clone();
            edit(&mut planet);
            assert_ne!(key(&planet), base);
        }
        assert_ne!(settings_key(&earth, 10.0, 1, 32), base);
        assert_ne!(settings_key(&earth, 0.0, 2, 32), base);
        assert_ne!(settings_key(&earth, 0.0, 1, 64), base);
    }
}
