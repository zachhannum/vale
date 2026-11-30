//! Presets for the star, the orbit, the rotation, and the atmosphere of a
//! planet. A preset of a group sets only the fields of its group. A climate
//! preset sets the star, the orbit, the rotation, and the air together.

use crate::{Humidity, Planet};

/// The luminosity of the Sun, in watts.
pub const SUN_LUMINOSITY_W: f64 = 3.828e26;
/// The mass of the Sun, in kilograms.
pub const SUN_MASS_KG: f64 = 1.988_4e30;
/// The astronomical unit, in meters.
pub const AU_M: f64 = 1.495_978_707e11;
/// The sidereal day of the Earth, in seconds.
pub const EARTH_SIDEREAL_DAY_S: f64 = 86_164.1;

/// True when two values differ by less than one part in a million.
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs())
}

/// A star by its spectral class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StarPreset {
    F,
    G,
    K,
    M,
}

impl StarPreset {
    pub const ALL: [StarPreset; 4] = [Self::F, Self::G, Self::K, Self::M];

    pub fn name(self) -> &'static str {
        match self {
            Self::F => "F",
            Self::G => "G",
            Self::K => "K",
            Self::M => "M",
        }
    }

    /// The temperature in kelvins, the luminosity and the mass in units of
    /// the Sun.
    fn values(self) -> (f64, f64, f64) {
        match self {
            Self::F => (6600.0, 2.5, 1.3),
            Self::G => (5772.0, 1.0, 1.0),
            Self::K => (4400.0, 0.2, 0.7),
            Self::M => (3200.0, 0.01, 0.3),
        }
    }

    pub fn apply(self, planet: &mut Planet) {
        let (t, l, m) = self.values();
        planet.star.temperature_k = t;
        planet.star.luminosity_w = l * SUN_LUMINOSITY_W;
        planet.star.mass_kg = m * SUN_MASS_KG;
    }

    pub fn matches(self, planet: &Planet) -> bool {
        let (t, l, m) = self.values();
        near(planet.star.temperature_k, t)
            && near(planet.star.luminosity_w, l * SUN_LUMINOSITY_W)
            && near(planet.star.mass_kg, m * SUN_MASS_KG)
    }

    /// The first preset that matches the planet.
    pub fn of(planet: &Planet) -> Option<StarPreset> {
        Self::ALL.into_iter().find(|p| p.matches(planet))
    }
}

/// A preset for the whole climate: the star, the orbit, the rotation, and
/// the air. It keeps the size, the gravity, and the moons of the planet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClimatePreset {
    EarthLike,
    Cold,
    HotHouse,
    TidallyLocked,
    Arid,
    Humid,
}

/// The values of a climate preset.
struct Climate {
    star: StarPreset,
    /// The semi-major axis, in astronomical units.
    distance_au: f64,
    eccentricity: f64,
    perihelion_deg: f64,
    /// The sidereal day in seconds, or `None` for a locked planet.
    sidereal_day_s: Option<f64>,
    tilt_deg: f64,
    pressure_pa: f64,
    co2_ppm: f64,
    ch4_ppm: f64,
    humidity: Humidity,
}

impl ClimatePreset {
    pub const ALL: [ClimatePreset; 6] = [
        Self::EarthLike,
        Self::Cold,
        Self::HotHouse,
        Self::TidallyLocked,
        Self::Arid,
        Self::Humid,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::EarthLike => "Earth-like",
            Self::Cold => "Cold",
            Self::HotHouse => "Hot house",
            Self::TidallyLocked => "Tidally locked",
            Self::Arid => "Arid",
            Self::Humid => "Humid",
        }
    }

    fn values(self) -> Climate {
        let earth = Climate {
            star: StarPreset::G,
            distance_au: 1.0,
            eccentricity: 0.0167,
            perihelion_deg: 282.9,
            sidereal_day_s: Some(EARTH_SIDEREAL_DAY_S),
            tilt_deg: 23.44,
            pressure_pa: 101_325.0,
            co2_ppm: 280.0,
            ch4_ppm: 0.722,
            humidity: Humidity::EarthLike,
        };
        match self {
            Self::EarthLike => earth,
            Self::Cold => Climate {
                distance_au: 1.10,
                co2_ppm: 180.0,
                ch4_ppm: 0.35,
                ..earth
            },
            Self::HotHouse => Climate {
                distance_au: 0.95,
                co2_ppm: 2000.0,
                ch4_ppm: 1.8,
                ..earth
            },
            Self::TidallyLocked => Climate {
                star: StarPreset::M,
                // The distance that gives the insolation of the Earth.
                distance_au: StarPreset::M.values().1.sqrt(),
                eccentricity: 0.0,
                sidereal_day_s: None,
                tilt_deg: 0.0,
                ..earth
            },
            Self::Arid => Climate {
                distance_au: 0.98,
                humidity: Humidity::Drier,
                ..earth
            },
            Self::Humid => Climate {
                co2_ppm: 560.0,
                ch4_ppm: 1.8,
                humidity: Humidity::Wetter,
                ..earth
            },
        }
    }

    pub fn apply(self, planet: &mut Planet) {
        let c = self.values();
        c.star.apply(planet);
        planet.orbit.semi_major_m = c.distance_au * AU_M;
        planet.orbit.eccentricity = c.eccentricity;
        planet.orbit.perihelion_deg = c.perihelion_deg;
        match c.sidereal_day_s {
            Some(day) => planet.rotation.sidereal_day_s = day,
            None => planet.lock(),
        }
        planet.rotation.tilt_deg = c.tilt_deg;
        planet.atmosphere.surface_pressure_pa = c.pressure_pa;
        planet.atmosphere.co2_ppm = c.co2_ppm;
        planet.atmosphere.ch4_ppm = c.ch4_ppm;
        planet.atmosphere.humidity = c.humidity;
    }

    pub fn matches(self, planet: &Planet) -> bool {
        let c = self.values();
        let day = match c.sidereal_day_s {
            Some(day) => near(planet.rotation.sidereal_day_s, day),
            None => planet.is_locked(),
        };
        c.star.matches(planet)
            && near(planet.orbit.semi_major_m, c.distance_au * AU_M)
            && near(planet.orbit.eccentricity, c.eccentricity)
            && near(planet.orbit.perihelion_deg, c.perihelion_deg)
            && day
            && (planet.rotation.tilt_deg - c.tilt_deg).abs() < 1e-6
            && near(planet.atmosphere.surface_pressure_pa, c.pressure_pa)
            && near(planet.atmosphere.co2_ppm, c.co2_ppm)
            && near(planet.atmosphere.ch4_ppm, c.ch4_ppm)
            && planet.atmosphere.humidity == c.humidity
    }
}

/// The one preset of `presets` to highlight for the planet: the last tapped
/// preset while it still matches, or else the first preset that matches.
pub fn highlight(
    presets: &[ClimatePreset],
    planet: &Planet,
    last_tap: Option<ClimatePreset>,
) -> Option<ClimatePreset> {
    last_tap
        .filter(|p| presets.contains(p) && p.matches(planet))
        .or_else(|| presets.iter().copied().find(|p| p.matches(planet)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A planet that no preset matches.
    fn odd() -> Planet {
        let mut planet = Planet::earth();
        planet.star.temperature_k = 5000.0;
        planet.star.luminosity_w = 0.5 * SUN_LUMINOSITY_W;
        planet.star.mass_kg = 0.8 * SUN_MASS_KG;
        planet.orbit.semi_major_m = 2.0 * AU_M;
        planet.orbit.eccentricity = 0.1;
        planet.orbit.perihelion_deg = 10.0;
        planet.rotation.sidereal_day_s = 50_000.0;
        planet.rotation.tilt_deg = 40.0;
        planet.atmosphere.surface_pressure_pa = 200_000.0;
        planet.atmosphere.co2_ppm = 1000.0;
        planet.atmosphere.ch4_ppm = 3.0;
        planet.atmosphere.humidity = Humidity::Wetter;
        planet
    }

    fn insolation(planet: &Planet) -> f64 {
        let a = planet.orbit.semi_major_m;
        planet.star.luminosity_w / (4.0 * std::f64::consts::PI * a * a)
    }

    #[test]
    fn each_preset_sets_only_its_group() {
        for p in StarPreset::ALL {
            let mut planet = odd();
            p.apply(&mut planet);
            assert!(p.matches(&planet));
            assert_eq!(StarPreset::of(&planet), Some(p));
            let before = odd();
            assert_eq!(planet.orbit, before.orbit);
            assert_eq!(planet.rotation, before.rotation);
            assert_eq!(planet.atmosphere, before.atmosphere);
        }
    }

    #[test]
    fn no_preset_matches_other_values() {
        let planet = odd();
        assert_eq!(StarPreset::of(&planet), None);
    }

    #[test]
    fn the_earth_matches_the_earth_presets() {
        let planet = Planet::earth();
        assert_eq!(StarPreset::of(&planet), Some(StarPreset::G));
    }

    #[test]
    fn earth_like_is_the_earth() {
        let mut planet = odd();
        ClimatePreset::EarthLike.apply(&mut planet);
        assert_eq!(planet, Planet::earth());
        assert!(ClimatePreset::EarthLike.matches(&Planet::earth()));
    }

    #[test]
    fn a_climate_preset_keeps_the_body_of_the_planet() {
        for p in ClimatePreset::ALL {
            let mut planet = odd();
            planet.radius_m = 3.0e6;
            planet.gravity = 4.0;
            planet.moons.clear();
            p.apply(&mut planet);
            assert!(p.matches(&planet), "{p:?}");
            assert_eq!(planet.radius_m, 3.0e6);
            assert_eq!(planet.gravity, 4.0);
            assert!(planet.moons.is_empty());
            assert_eq!(highlight(&ClimatePreset::ALL, &planet, None), Some(p));
        }
    }

    #[test]
    fn the_climate_presets_have_their_values() {
        let mut planet = Planet::earth();
        ClimatePreset::Cold.apply(&mut planet);
        assert!(near(planet.orbit.semi_major_m, 1.10 * AU_M));
        assert_eq!(planet.atmosphere.co2_ppm, 180.0);
        ClimatePreset::HotHouse.apply(&mut planet);
        assert!(near(planet.orbit.semi_major_m, 0.95 * AU_M));
        assert_eq!(planet.atmosphere.co2_ppm, 2000.0);
        ClimatePreset::TidallyLocked.apply(&mut planet);
        assert!(StarPreset::M.matches(&planet));
        assert!(planet.is_locked());
        assert_eq!(planet.rotation.tilt_deg, 0.0);
        assert_eq!(planet.orbit.eccentricity, 0.0);
        let earth = insolation(&Planet::earth());
        assert!((insolation(&planet) / earth - 1.0).abs() < 0.01);
    }

    #[test]
    fn the_humidity_presets_have_their_values() {
        let mut planet = Planet::earth();
        ClimatePreset::Arid.apply(&mut planet);
        assert!(near(planet.orbit.semi_major_m, 0.98 * AU_M));
        assert!(StarPreset::G.matches(&planet));
        assert_eq!(planet.atmosphere.humidity, Humidity::Drier);
        assert_eq!(planet.atmosphere.co2_ppm, 280.0);
        assert_eq!(planet.atmosphere.ch4_ppm, 0.722);
        assert!(!ClimatePreset::EarthLike.matches(&planet));
        ClimatePreset::Humid.apply(&mut planet);
        assert!(near(planet.orbit.semi_major_m, AU_M));
        assert_eq!(planet.atmosphere.humidity, Humidity::Wetter);
        assert_eq!(planet.atmosphere.co2_ppm, 560.0);
        assert_eq!(planet.atmosphere.ch4_ppm, 1.8);
        assert_eq!(
            highlight(&ClimatePreset::ALL, &planet, None),
            Some(ClimatePreset::Humid)
        );
    }

    #[test]
    fn the_humidity_matters_to_a_climate_preset() {
        let mut planet = Planet::earth();
        assert_eq!(planet.atmosphere.humidity, Humidity::EarthLike);
        planet.atmosphere.humidity = Humidity::Drier;
        assert!(!ClimatePreset::EarthLike.matches(&planet));
        assert!(!ClimatePreset::Arid.matches(&planet));
    }

    #[test]
    fn the_evaporation_factor_grows_with_the_humidity() {
        let factors = Humidity::ALL.map(Humidity::evaporation_factor);
        assert_eq!(factors, [0.5, 1.0, 1.5]);
        assert_eq!(Humidity::default(), Humidity::EarthLike);
    }

    #[test]
    fn no_climate_preset_matches_other_values() {
        assert_eq!(highlight(&ClimatePreset::ALL, &odd(), None), None);
        let mut planet = Planet::earth();
        planet.rotation.tilt_deg = 30.0;
        assert_eq!(highlight(&ClimatePreset::ALL, &planet, None), None);
    }

    #[test]
    fn only_one_of_two_equal_presets_has_the_highlight() {
        let earth = Planet::earth();
        let twins = [ClimatePreset::EarthLike, ClimatePreset::EarthLike];
        let lit = highlight(&twins, &earth, None);
        // A tile has the highlight when it is the first tile of that preset.
        let tiles: Vec<bool> = (0..twins.len())
            .map(|i| lit == Some(twins[i]) && twins.iter().position(|&q| Some(q) == lit) == Some(i))
            .collect();
        assert_eq!(tiles, [true, false]);
    }

    #[test]
    fn the_last_tapped_preset_keeps_the_highlight_while_it_matches() {
        let earth = Planet::earth();
        let all = ClimatePreset::ALL;
        assert_eq!(
            highlight(&all, &earth, Some(ClimatePreset::Cold)),
            Some(ClimatePreset::EarthLike)
        );
        assert_eq!(
            highlight(&all, &earth, Some(ClimatePreset::EarthLike)),
            Some(ClimatePreset::EarthLike)
        );
    }
}
