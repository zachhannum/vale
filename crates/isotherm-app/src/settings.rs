//! The settings of the planet: the sections of the rail, the fields with a
//! slider, and the rule that marks a section that differs from Earth.

use isotherm_world::presets::{AU_M, SUN_LUMINOSITY_W};
use isotherm_world::{Planet, World};
use vale_shell::pad::icons::Icon;
use vale_shell::pad::number::Scale;

use crate::app::grouped;

/// The model has moons. The Moons cell of the rail is hidden until then.
pub const MODEL_HAS_MOONS: bool = false;

/// Two numbers that differ by less than this share are the same.
const NEAR: f64 = 1e-6;

/// A section of the rail, with its card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Section {
    Terrain,
    Star,
    Orbit,
    Rotation,
    Air,
    Moons,
    Presets,
}

impl Section {
    /// The sections in the order of the rail. Presets is below a divider.
    pub const ALL: [Section; 7] = [
        Section::Terrain,
        Section::Star,
        Section::Orbit,
        Section::Rotation,
        Section::Air,
        Section::Moons,
        Section::Presets,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Section::Terrain => "Terrain",
            Section::Star => "Star",
            Section::Orbit => "Orbit",
            Section::Rotation => "Rotation",
            Section::Air => "Air",
            Section::Moons => "Moons",
            Section::Presets => "Presets",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Section::Terrain => Icon::Terrain,
            Section::Star => Icon::Star,
            Section::Orbit => Icon::Orbit,
            Section::Rotation => Icon::Rotation,
            Section::Air => Icon::Air,
            Section::Moons => Icon::Moons,
            Section::Presets => Icon::Presets,
        }
    }

    /// The section shows in the rail.
    pub fn visible(self) -> bool {
        self != Section::Moons || MODEL_HAS_MOONS
    }

    /// The id of the card of the dot of the cell, for the tests.
    pub fn dot_id(self) -> &'static str {
        match self {
            Section::Terrain => "dot-terrain",
            Section::Star => "dot-star",
            Section::Orbit => "dot-orbit",
            Section::Rotation => "dot-rotation",
            Section::Air => "dot-air",
            Section::Moons => "dot-moons",
            Section::Presets => "dot-presets",
        }
    }

    /// The id of the card of the section.
    pub fn card_id(self) -> &'static str {
        match self {
            Section::Terrain => "card-terrain",
            Section::Star => "card-star",
            Section::Orbit => "card-orbit",
            Section::Rotation => "card-rotation",
            Section::Air => "card-air",
            Section::Moons => "card-moons",
            Section::Presets => "card-presets",
        }
    }

    /// The section that a name on the command line names, for example
    /// "air".
    pub fn from_name(name: &str) -> Option<Section> {
        Section::ALL
            .into_iter()
            .find(|s| s.name().eq_ignore_ascii_case(name))
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= NEAR * a.abs().max(b.abs()).max(1e-300)
}

/// True when the settings of a section differ from those of the Earth.
pub fn differs_from_earth(section: Section, world: &World) -> bool {
    let p = &world.planet;
    let e = Planet::earth();
    match section {
        Section::Terrain => world.terrain.sea_level_m != 0.0,
        Section::Star => {
            !near(p.star.temperature_k, e.star.temperature_k)
                || !near(p.star.luminosity_w, e.star.luminosity_w)
                || !near(p.star.mass_kg, e.star.mass_kg)
        }
        Section::Orbit => {
            !near(p.orbit.semi_major_m, e.orbit.semi_major_m)
                || !near(p.orbit.eccentricity, e.orbit.eccentricity)
                || isotherm_sim::sun::closest_approach_month(p)
                    != isotherm_sim::sun::closest_approach_month(&e)
        }
        Section::Rotation => {
            !near(p.rotation.tilt_deg, e.rotation.tilt_deg)
                || !near(p.solar_day_s(), e.solar_day_s())
                || p.is_locked() != e.is_locked()
        }
        Section::Air => {
            !near(
                p.atmosphere.surface_pressure_pa,
                e.atmosphere.surface_pressure_pa,
            ) || !near(p.atmosphere.co2_ppm, e.atmosphere.co2_ppm)
                || !near(p.atmosphere.ch4_ppm, e.atmosphere.ch4_ppm)
        }
        Section::Moons => p.moons != e.moons,
        Section::Presets => false,
    }
}

/// A field of the planet with a slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Temperature,
    Luminosity,
    Distance,
    Eccentricity,
    Tilt,
    DayLength,
    Pressure,
    Co2,
}

impl Setting {
    pub const ALL: [Setting; 8] = [
        Setting::Temperature,
        Setting::Luminosity,
        Setting::Distance,
        Setting::Eccentricity,
        Setting::Tilt,
        Setting::DayLength,
        Setting::Pressure,
        Setting::Co2,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Setting::Temperature => "Temperature",
            Setting::Luminosity => "Luminosity",
            Setting::Distance => "Distance",
            Setting::Eccentricity => "Eccentricity",
            Setting::Tilt => "Tilt",
            Setting::DayLength => "Day length",
            Setting::Pressure => "Surface pressure",
            Setting::Co2 => "CO₂",
        }
    }

    /// The section of the card that holds the slider.
    pub fn section(self) -> Section {
        match self {
            Setting::Temperature | Setting::Luminosity => Section::Star,
            Setting::Distance | Setting::Eccentricity => Section::Orbit,
            Setting::Tilt | Setting::DayLength => Section::Rotation,
            Setting::Pressure | Setting::Co2 => Section::Air,
        }
    }

    /// The range of the slider in the unit of the value text, and whether
    /// the slider has a log scale.
    pub fn range(self) -> (f64, f64, bool) {
        match self {
            Setting::Temperature => (2300.0, 10_000.0, false),
            Setting::Luminosity => (1e-4, 100.0, true),
            Setting::Distance => (0.01, 30.0, true),
            Setting::Eccentricity => (0.0, 0.9, false),
            Setting::Tilt => (0.0, 180.0, false),
            Setting::DayLength => (1.0, 10_000.0, true),
            Setting::Pressure => (0.01, 100.0, true),
            Setting::Co2 => (1.0, 100_000.0, true),
        }
    }

    /// The scale of the slider.
    pub fn scale(self) -> Scale {
        if self.range().2 {
            Scale::Log
        } else {
            Scale::Linear
        }
    }

    /// The value in the unit of the value text: kelvins, luminosities of
    /// the Sun, astronomical units, degrees, hours, bars, and ppm.
    pub fn get(self, planet: &Planet) -> f64 {
        match self {
            Setting::Temperature => planet.star.temperature_k,
            Setting::Luminosity => planet.star.luminosity_w / SUN_LUMINOSITY_W,
            Setting::Distance => planet.orbit.semi_major_m / AU_M,
            Setting::Eccentricity => planet.orbit.eccentricity,
            Setting::Tilt => planet.rotation.tilt_deg,
            Setting::DayLength => planet.solar_day_s() / 3600.0,
            Setting::Pressure => planet.atmosphere.surface_pressure_pa / 1e5,
            Setting::Co2 => planet.atmosphere.co2_ppm,
        }
    }

    /// The value of the Earth, for the mark of the slider.
    pub fn earth(self) -> f64 {
        self.get(&Planet::earth())
    }

    /// Sets the value in the unit of the value text. A locked planet stays
    /// locked.
    pub fn set(self, planet: &mut Planet, value: f64) {
        planet.keep_lock(|planet| match self {
            Setting::Temperature => planet.star.temperature_k = value,
            Setting::Luminosity => planet.star.luminosity_w = value * SUN_LUMINOSITY_W,
            Setting::Distance => planet.orbit.semi_major_m = value * AU_M,
            Setting::Eccentricity => planet.orbit.eccentricity = value,
            Setting::Tilt => planet.rotation.tilt_deg = value,
            Setting::DayLength => planet.set_solar_day_s(value * 3600.0),
            Setting::Pressure => planet.atmosphere.surface_pressure_pa = value * 1e5,
            Setting::Co2 => planet.atmosphere.co2_ppm = value,
        });
    }

    /// The value as the app shows it, for example "5,772 K".
    pub fn text(self, value: f64) -> String {
        match self {
            Setting::Temperature => format!("{} K", grouped(value)),
            Setting::Luminosity => format!("{} × Sun", significant(value)),
            Setting::Distance => format!("{} AU", significant(value)),
            Setting::Eccentricity => format!("{value:.3}"),
            Setting::Tilt => format!("{value:.1}°"),
            Setting::DayLength if value < 100.0 => format!("{value:.1} h"),
            Setting::DayLength => format!("{} h", grouped(value)),
            Setting::Pressure => format!("{} bar", significant(value)),
            Setting::Co2 if value < 10.0 => format!("{value:.1} ppm"),
            Setting::Co2 => format!("{} ppm", grouped(value)),
        }
    }
}

/// A number with three significant digits, or a whole number from 100.
pub fn significant(value: f64) -> String {
    if value >= 100.0 {
        return grouped(value);
    }
    let magnitude = value.abs().max(1e-12).log10().floor() as i32;
    let decimals = (2 - magnitude).clamp(0, 5) as usize;
    format!("{value:.decimals$}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_earth_differs_from_earth_in_no_section() {
        let world = World::flat("Earth", Planet::earth(), 4);
        for section in Section::ALL {
            assert!(!differs_from_earth(section, &world), "{section:?}");
        }
    }

    #[test]
    fn each_section_differs_from_earth_after_a_change_of_its_settings() {
        type Edit = fn(&mut World);
        let edits: [(Section, Edit); 5] = [
            (Section::Terrain, |w| w.terrain.sea_level_m = 10.0),
            (Section::Star, |w| w.planet.star.temperature_k = 5000.0),
            (Section::Orbit, |w| {
                isotherm_sim::sun::set_closest_approach_month(&mut w.planet, 6)
            }),
            (Section::Rotation, |w| w.planet.lock()),
            (Section::Air, |w| w.planet.atmosphere.ch4_ppm = 2.0),
        ];
        for (section, edit) in edits {
            let mut world = World::flat("Earth", Planet::earth(), 4);
            edit(&mut world);
            for other in Section::ALL {
                let differs = differs_from_earth(other, &world);
                assert_eq!(differs, other == section, "{section:?} {other:?}");
            }
        }
    }

    #[test]
    fn a_value_has_three_significant_digits() {
        assert_eq!(significant(1.0), "1.00");
        assert_eq!(significant(0.0123), "0.0123");
        assert_eq!(significant(1234.0), "1,234");
    }
}
