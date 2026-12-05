//! Global values of a planet that the cards show without a run: the
//! habitable zone of the star and the greenhouse warming of the air.

use isotherm_world::presets::{AU_M, SUN_LUMINOSITY_W};
use isotherm_world::{Planet, Star};

use crate::model::{Params, SIGMA};
use crate::setup::Longwave;

/// The coefficients of Kopparapu et al. (2014), Table 1, for the recent
/// Venus and the early Mars: `S_eff,⊙`, `a`, `b`, `c`, and `d`.
const RECENT_VENUS: [f64; 5] = [1.776, 2.136e-4, 2.533e-8, -1.332e-11, -3.097e-15];
const EARLY_MARS: [f64; 5] = [0.32, 5.547e-5, 1.526e-9, -2.874e-12, -5.011e-16];
/// The range of the temperature of the star of the fit, in K.
const FIT_K: (f64, f64) = (2600.0, 7200.0);
/// The planetary albedo of the Earth.
pub const PLANETARY_ALBEDO: f64 = 0.30;
/// The highest surface temperature that the greenhouse search tries, in K.
const MAX_SURFACE_K: f64 = 700.0;

/// The inner and the outer edge of the habitable zone of `star`, in AU:
/// the limits of the recent Venus and the early Mars.
pub fn habitable_zone_au(star: &Star) -> (f64, f64) {
    let t = star.temperature_k.clamp(FIT_K.0, FIT_K.1) - 5780.0;
    let l = star.luminosity_w / SUN_LUMINOSITY_W;
    let edge = |[s, a, b, c, d]: [f64; 5]| {
        let s_eff = s + t * (a + t * (b + t * (c + t * d)));
        (l / s_eff).sqrt()
    };
    (edge(RECENT_VENUS), edge(EARLY_MARS))
}

/// The mean flux of the star over the orbit and over the sphere that the
/// planet absorbs, in W/m².
fn absorbed_flux(planet: &Planet) -> f64 {
    let a = planet.orbit.semi_major_m;
    let e = planet.orbit.eccentricity;
    let s = planet.star.luminosity_w / (4.0 * std::f64::consts::PI * a * a * (1.0 - e * e).sqrt());
    s * (1.0 - PLANETARY_ALBEDO) / 4.0
}

/// The temperature of the planet with no air, in K.
pub fn bare_temperature_k(planet: &Planet) -> f64 {
    (absorbed_flux(planet) / SIGMA).powf(0.25)
}

/// The mean surface temperature under the atmosphere and the cloud cover
/// `mean_cloud`, in K: the
/// lowest temperature where the outgoing infrared equals the absorbed
/// flux. None if the water vapor feedback runs away.
pub fn gray_surface_k(planet: &Planet, params: &Params) -> Option<f64> {
    let absorbed = absorbed_flux(planet);
    let air = &planet.atmosphere;
    // With no air, the planet holds no vapor and no clouds.
    if air.surface_pressure_pa <= 0.0 {
        return Some(bare_temperature_k(planet));
    }
    let longwave = Longwave::new(params, air, planet.gravity);
    let excess = |t: f64| longwave.cloudy_olr(t, params.mean_cloud).0 - absorbed;
    // The outgoing infrared is at most σT⁴, so the root is above the bare
    // temperature.
    let mut lo = bare_temperature_k(planet);
    let mut hi = lo;
    while excess(hi) < 0.0 {
        lo = hi;
        hi += 1.0;
        if hi > MAX_SURFACE_K {
            return None;
        }
    }
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if excess(mid) < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(0.5 * (lo + hi))
}

/// The greenhouse warming, in K: the mean surface temperature under the
/// gray atmosphere less the temperature with no air.
pub fn greenhouse_warming_k(planet: &Planet, params: &Params) -> Option<f64> {
    Some(gray_surface_k(planet, params)? - bare_temperature_k(planet))
}

/// A distance in AU.
pub fn au(meters: f64) -> f64 {
    meters / AU_M
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_habitable_zone_of_the_sun_is_from_0_75_to_1_77_au() {
        // Kopparapu et al. (2013, 2014) give 0.75 AU and 1.77 AU.
        let (inner, outer) = habitable_zone_au(&Planet::earth().star);
        assert!((inner - 0.75).abs() < 0.01, "{inner}");
        assert!((outer - 1.77).abs() < 0.01, "{outer}");
    }

    #[test]
    fn the_habitable_zone_follows_the_luminosity_and_the_temperature() {
        let mut star = Planet::earth().star;
        let (inner, outer) = habitable_zone_au(&star);
        star.luminosity_w *= 4.0;
        let (inner4, outer4) = habitable_zone_au(&star);
        assert!((inner4 / inner - 2.0).abs() < 1e-9);
        assert!((outer4 / outer - 2.0).abs() < 1e-9);
        star.temperature_k = 3200.0;
        let (cool, _) = habitable_zone_au(&star);
        assert!(cool > inner4, "a cool star warms more at the same flux");
    }

    #[test]
    fn the_greenhouse_warming_of_the_earth_is_33_k() {
        // The Earth has 288 K at the surface and 255 K with no air, from
        // Pierrehumbert (2010), Section 3.1.
        let mut earth = Planet::earth();
        earth.atmosphere.co2_ppm = 1000.0;
        isotherm_world::presets::ClimatePreset::EarthLike.apply(&mut earth);
        let params = Params::earth();
        let bare = bare_temperature_k(&earth);
        assert!((bare - 255.0).abs() < 1.5, "{bare}");
        let warming = greenhouse_warming_k(&earth, &params).unwrap();
        assert!((warming - 33.0).abs() < 2.0, "{warming}");
    }

    #[test]
    fn more_co2_warms_more_and_no_air_warms_nothing() {
        let params = Params::earth();
        let mut planet = Planet::earth();
        let earth = greenhouse_warming_k(&planet, &params).unwrap();
        planet.atmosphere.co2_ppm = 2000.0;
        assert!(greenhouse_warming_k(&planet, &params).unwrap() > earth);
        planet.atmosphere.surface_pressure_pa = 0.0;
        let none = greenhouse_warming_k(&planet, &params).unwrap();
        assert!(none.abs() < 0.01, "{none}");
    }
}
