//! The yearly log of a run, the rule that stops a stable run, and the key
//! of the settings of a run.

use isotherm_fields::{Field, KEEP_YEARS, Means};
use isotherm_world::Planet;

/// The largest drift of the yearly global mean temperature of a stable run,
/// in K per year.
pub const STABLE_K: f64 = 0.02;
/// The number of the last years whose trend decides that a run is stable.
pub const STABLE_YEARS: usize = 8;
/// The largest mean imbalance of the radiation at the top of the atmosphere
/// over the last [`STABLE_YEARS`] years of a stable run, in W/m².
pub const STABLE_W: f64 = 0.5;
/// The number of years in a row whose trend is below [`STABLE_K`] after
/// which a run that is not stable ends as [`RunEnd::Unbalanced`]. Its
/// temperature no longer changes, but its imbalance stays above
/// [`STABLE_W`].
pub const FLAT_YEARS: usize = 20;

/// The fields of the result of a run: the mean of the last years of a
/// stable run, else the last finished year. `None` before the first year
/// ends.
pub fn result_fields(means: &Means, end: Option<RunEnd>) -> Option<Vec<Field>> {
    match end {
        Some(RunEnd::Stable | RunEnd::Unbalanced) => means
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

/// The global means of the radiation at the top of the atmosphere over one
/// model year, in W/m². The clear sky is the same step with no cloud.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radiation {
    /// The light of the star at the top of the atmosphere.
    pub incoming_w: f64,
    pub absorbed_w: f64,
    pub outgoing_w: f64,
    pub clear_absorbed_w: f64,
    pub clear_outgoing_w: f64,
}

impl Radiation {
    /// The light that the planet reflects under a clear sky.
    pub fn clear_reflected_w(&self) -> f64 {
        self.incoming_w - self.clear_absorbed_w
    }

    /// The shortwave cloud effect, negative where the clouds cool.
    pub fn shortwave_effect_w(&self) -> f64 {
        self.absorbed_w - self.clear_absorbed_w
    }

    /// The longwave cloud effect, positive where the clouds warm.
    pub fn longwave_effect_w(&self) -> f64 {
        self.clear_outgoing_w - self.outgoing_w
    }
}

/// The sums of the clear sky of the current year and the radiation of the
/// last year whose steps all ran in memory. The world file does not keep
/// them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClearSky {
    /// The sums over the steps of the global means of the light at the top
    /// of the atmosphere and of the absorbed light and the outgoing
    /// infrared under a clear sky, in W/m².
    pub sums: [f64; 3],
    /// The steps of the sums.
    pub steps: u32,
    pub radiation: Option<Radiation>,
}

/// Why a run stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunEnd {
    /// The yearly global mean temperature stopped changing, and the
    /// radiation at the top of the atmosphere is balanced.
    Stable,
    /// A value of the state is not finite or not physical.
    Failed,
    /// The yearly global mean temperature stopped changing for
    /// [`FLAT_YEARS`] years, but the radiation at the top of the atmosphere
    /// is not balanced.
    Unbalanced,
}

impl RunEnd {
    /// The name of the end in the world file.
    pub fn key(self) -> &'static str {
        match self {
            RunEnd::Stable => "stable",
            RunEnd::Failed => "failed",
            RunEnd::Unbalanced => "unbalanced",
        }
    }

    pub fn from_key(key: &str) -> Option<RunEnd> {
        [RunEnd::Stable, RunEnd::Failed, RunEnd::Unbalanced]
            .into_iter()
            .find(|e| e.key() == key)
    }
}

/// True when the trend of the last [`STABLE_YEARS`] yearly means, the slope
/// of their least-squares line, is below [`STABLE_K`] per year, and the mean
/// of the absorbed light minus the outgoing infrared over those years is
/// below [`STABLE_W`]. The trend and not each change of a year decides, so
/// that the noise of one year does not end a run that still drifts. The
/// imbalance keeps a run going while its deep ocean still takes or gives
/// heat slowly.
pub fn is_stable(years: &[YearSummary]) -> bool {
    if years.len() < STABLE_YEARS {
        return false;
    }
    let last = &years[years.len() - STABLE_YEARS..];
    let n = STABLE_YEARS as f64;
    let imbalance = last
        .iter()
        .map(|y| y.absorbed_w - y.outgoing_w)
        .sum::<f64>()
        / n;
    is_flat(last) && imbalance.abs() < STABLE_W
}

/// True when a run is not stable, but the trend of each of the last
/// [`FLAT_YEARS`] runs of [`STABLE_YEARS`] yearly means is below
/// [`STABLE_K`] per year.
pub fn is_unbalanced(years: &[YearSummary]) -> bool {
    !is_stable(years)
        && years.len() >= STABLE_YEARS + FLAT_YEARS - 1
        && (0..FLAT_YEARS).all(|k| {
            let end = years.len() - k;
            is_flat(&years[end - STABLE_YEARS..end])
        })
}

/// True when the slope of the least-squares line of `last` is below
/// [`STABLE_K`] per year.
fn is_flat(last: &[YearSummary]) -> bool {
    let n = last.len() as f64;
    let t_mean = (n - 1.0) / 2.0;
    let y_mean = last.iter().map(|y| y.mean_c).sum::<f64>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (i, y) in last.iter().enumerate() {
        let dt = i as f64 - t_mean;
        sxy += dt * (y.mean_c - y_mean);
        sxx += dt * dt;
    }
    (sxy / sxx).abs() < STABLE_K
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
        let flat = |means: &[f64]| -> Vec<YearSummary> {
            means
                .iter()
                .map(|&mean_c| YearSummary {
                    mean_c,
                    absorbed_w: 240.0,
                    outgoing_w: 240.0,
                })
                .collect()
        };
        assert!(!is_stable(&[]));
        assert!(!is_stable(&flat(&[10.0; 7])));
        assert!(is_stable(&flat(&[10.0; 8])));
        // Noise of ±0.1 K around a flat mean is stable.
        let noisy = [5.0, 10.1, 9.9, 10.1, 9.9, 10.1, 9.9, 10.1, 9.9];
        assert!(is_stable(&flat(&noisy)));
        // A drift of 0.03 K per year is not, even with changes below 0.05 K.
        let drift: Vec<f64> = (0..10).map(|i| 10.0 - 0.03 * i as f64).collect();
        assert!(!is_stable(&flat(&drift)));
        let slow: Vec<f64> = (0..10).map(|i| 10.0 - 0.01 * i as f64).collect();
        assert!(is_stable(&flat(&slow)));
    }

    #[test]
    fn a_run_that_still_loses_heat_is_not_stable() {
        let years = |imbalance: f64| -> Vec<YearSummary> {
            (0..8)
                .map(|_| YearSummary {
                    mean_c: 10.0,
                    absorbed_w: 240.0,
                    outgoing_w: 240.0 - imbalance,
                })
                .collect()
        };
        assert!(is_stable(&years(0.4)));
        assert!(is_stable(&years(-0.4)));
        assert!(!is_stable(&years(0.6)));
        assert!(!is_stable(&years(-0.6)));
    }

    #[test]
    fn a_flat_run_that_stays_unbalanced_ends_after_the_flat_years() {
        let year = |mean_c: f64| YearSummary {
            mean_c,
            absorbed_w: 240.0,
            outgoing_w: 239.0,
        };
        // Ten years of drift, then flat years.
        let mut years: Vec<YearSummary> = (0..10).map(|i| year(i as f64)).collect();
        let mut ended = None;
        for k in 0..60 {
            years.push(year(10.0));
            assert!(!is_stable(&years));
            if is_unbalanced(&years) {
                ended = Some(k + 1);
                break;
            }
        }
        // The run ends when the last FLAT_YEARS windows of STABLE_YEARS are flat.
        assert_eq!(ended, Some(STABLE_YEARS + FLAT_YEARS - 1));
        // A drift of 0.03 K per year is never flat.
        let drift: Vec<YearSummary> = (0..60).map(|i| year(10.0 - 0.03 * i as f64)).collect();
        assert!(!is_unbalanced(&drift));
    }

    #[test]
    fn run_end_keys_round_trip() {
        for end in [RunEnd::Stable, RunEnd::Failed, RunEnd::Unbalanced] {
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
