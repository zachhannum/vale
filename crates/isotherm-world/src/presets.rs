//! Presets for the star, the orbit, the rotation, and the atmosphere of a
//! planet. A preset of a group sets only the fields of its group. A climate
//! preset sets the star, the orbit, the rotation, and the air together.

use crate::Planet;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrbitPreset {
    /// The orbit of the Earth.
    Earth,
    /// The distance that gives the insolation of the Earth for the star of
    /// the planet.
    Temperate,
    /// An eccentric orbit at the temperate distance.
    Eccentric,
}

impl OrbitPreset {
    pub const ALL: [OrbitPreset; 3] = [Self::Earth, Self::Temperate, Self::Eccentric];

    pub fn name(self) -> &'static str {
        match self {
            Self::Earth => "Earth",
            Self::Temperate => "Temperate",
            Self::Eccentric => "Eccentric",
        }
    }

    /// The semi-major axis in meters, the eccentricity, and the longitude
    /// of the perihelion in degrees.
    fn values(self, planet: &Planet) -> (f64, f64, f64) {
        let temperate = (planet.star.luminosity_w / SUN_LUMINOSITY_W).sqrt() * AU_M;
        match self {
            Self::Earth => (AU_M, 0.0167, 282.9),
            Self::Temperate => (temperate, 0.0167, 282.9),
            Self::Eccentric => (temperate, 0.3, 282.9),
        }
    }

    pub fn apply(self, planet: &mut Planet) {
        let (a, e, p) = self.values(planet);
        planet.orbit.semi_major_m = a;
        planet.orbit.eccentricity = e;
        planet.orbit.perihelion_deg = p;
    }

    pub fn matches(self, planet: &Planet) -> bool {
        let (a, e, p) = self.values(planet);
        near(planet.orbit.semi_major_m, a)
            && near(planet.orbit.eccentricity, e)
            && near(planet.orbit.perihelion_deg, p)
    }

    pub fn of(planet: &Planet) -> Option<OrbitPreset> {
        Self::ALL.into_iter().find(|p| p.matches(planet))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RotationPreset {
    /// The day and the tilt of the Earth.
    Earth,
    /// One side faces the star, with no tilt.
    Locked,
    /// A sidereal day of 10 hours and the tilt of the Earth.
    Fast,
    /// The day of the Earth and an axis in the plane of the orbit.
    Sideways,
}

impl RotationPreset {
    pub const ALL: [RotationPreset; 4] = [Self::Earth, Self::Locked, Self::Fast, Self::Sideways];

    pub fn name(self) -> &'static str {
        match self {
            Self::Earth => "Earth",
            Self::Locked => "Locked",
            Self::Fast => "Fast",
            Self::Sideways => "Sideways",
        }
    }

    /// The sidereal day in seconds and the tilt in degrees.
    fn values(self, planet: &Planet) -> (f64, f64) {
        match self {
            Self::Earth => (EARTH_SIDEREAL_DAY_S, 23.44),
            Self::Locked => (planet.orbital_period_s(), 0.0),
            Self::Fast => (36_000.0, 23.44),
            Self::Sideways => (EARTH_SIDEREAL_DAY_S, 90.0),
        }
    }

    pub fn apply(self, planet: &mut Planet) {
        let (day, tilt) = self.values(planet);
        planet.rotation.sidereal_day_s = day;
        planet.rotation.tilt_deg = tilt;
    }

    pub fn matches(self, planet: &Planet) -> bool {
        let (day, tilt) = self.values(planet);
        let day_matches = match self {
            Self::Locked => planet.is_locked(),
            _ => near(planet.rotation.sidereal_day_s, day),
        };
        day_matches && (planet.rotation.tilt_deg - tilt).abs() < 1e-6
    }

    pub fn of(planet: &Planet) -> Option<RotationPreset> {
        Self::ALL.into_iter().find(|p| p.matches(planet))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtmospherePreset {
    Earth,
    Thin,
    Thick,
}

impl AtmospherePreset {
    pub const ALL: [AtmospherePreset; 3] = [Self::Earth, Self::Thin, Self::Thick];

    pub fn name(self) -> &'static str {
        match self {
            Self::Earth => "Earth",
            Self::Thin => "Thin",
            Self::Thick => "Thick",
        }
    }

    /// The surface pressure in pascals, and CO2 and CH4 in ppm.
    fn values(self) -> (f64, f64, f64) {
        match self {
            Self::Earth => (101_325.0, 280.0, 0.722),
            Self::Thin => (30_000.0, 280.0, 0.722),
            Self::Thick => (300_000.0, 5_000.0, 1.8),
        }
    }

    pub fn apply(self, planet: &mut Planet) {
        let (p, co2, ch4) = self.values();
        planet.atmosphere.surface_pressure_pa = p;
        planet.atmosphere.co2_ppm = co2;
        planet.atmosphere.ch4_ppm = ch4;
    }

    pub fn matches(self, planet: &Planet) -> bool {
        let (p, co2, ch4) = self.values();
        near(planet.atmosphere.surface_pressure_pa, p)
            && near(planet.atmosphere.co2_ppm, co2)
            && near(planet.atmosphere.ch4_ppm, ch4)
    }

    pub fn of(planet: &Planet) -> Option<AtmospherePreset> {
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
}

impl ClimatePreset {
    pub const ALL: [ClimatePreset; 4] = [
        Self::EarthLike,
        Self::Cold,
        Self::HotHouse,
        Self::TidallyLocked,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::EarthLike => "Earth-like",
            Self::Cold => "Cold",
            Self::HotHouse => "Hot house",
            Self::TidallyLocked => "Tidally locked",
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
        for p in OrbitPreset::ALL {
            let mut planet = odd();
            p.apply(&mut planet);
            assert!(p.matches(&planet));
            let before = odd();
            assert_eq!(planet.star, before.star);
            assert_eq!(planet.rotation, before.rotation);
            assert_eq!(planet.atmosphere, before.atmosphere);
        }
        for p in RotationPreset::ALL {
            let mut planet = odd();
            p.apply(&mut planet);
            assert!(p.matches(&planet));
            assert_eq!(RotationPreset::of(&planet), Some(p));
            let before = odd();
            assert_eq!(planet.star, before.star);
            assert_eq!(planet.orbit, before.orbit);
            assert_eq!(planet.atmosphere, before.atmosphere);
        }
        for p in AtmospherePreset::ALL {
            let mut planet = odd();
            p.apply(&mut planet);
            assert!(p.matches(&planet));
            assert_eq!(AtmospherePreset::of(&planet), Some(p));
            let before = odd();
            assert_eq!(planet.star, before.star);
            assert_eq!(planet.orbit, before.orbit);
            assert_eq!(planet.rotation, before.rotation);
        }
    }

    #[test]
    fn no_preset_matches_other_values() {
        let planet = odd();
        assert_eq!(StarPreset::of(&planet), None);
        assert_eq!(OrbitPreset::of(&planet), None);
        assert_eq!(RotationPreset::of(&planet), None);
        assert_eq!(AtmospherePreset::of(&planet), None);
    }

    #[test]
    fn the_earth_matches_the_earth_presets() {
        let planet = Planet::earth();
        assert_eq!(StarPreset::of(&planet), Some(StarPreset::G));
        assert_eq!(OrbitPreset::of(&planet), Some(OrbitPreset::Earth));
        assert_eq!(RotationPreset::of(&planet), Some(RotationPreset::Earth));
        assert_eq!(AtmospherePreset::of(&planet), Some(AtmospherePreset::Earth));
    }

    #[test]
    fn the_temperate_orbit_gives_the_insolation_of_the_earth() {
        let earth = insolation(&Planet::earth());
        for star in StarPreset::ALL {
            let mut planet = Planet::earth();
            star.apply(&mut planet);
            OrbitPreset::Temperate.apply(&mut planet);
            let flux = insolation(&planet);
            assert!((flux / earth - 1.0).abs() < 0.01, "{star:?}: {flux}");
        }
    }

    #[test]
    fn the_locked_preset_has_no_solar_day() {
        for star in StarPreset::ALL {
            let mut planet = Planet::earth();
            star.apply(&mut planet);
            OrbitPreset::Temperate.apply(&mut planet);
            RotationPreset::Locked.apply(&mut planet);
            assert_eq!(planet.solar_day_s(), f64::INFINITY);
            assert!(planet.is_locked());
        }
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
