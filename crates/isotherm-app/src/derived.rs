//! The values of a layer in the cells of the model: an output, the speed
//! of a flow, or a value that the app derives from the outputs.

use isotherm_fields::{Output, Period};
use isotherm_sim::derived;
use isotherm_world::Planet;

use crate::explore::{Layer, cell_center};
use crate::run::Maps;

/// The values of the planet that the derived layers need.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Derive {
    /// The surface pressure, in Pa.
    pub pressure_pa: f64,
    /// The declination of the star in the middle of each month, in radians.
    pub declinations: [f64; 12],
    /// The days of a month, in days of 86,400 s.
    pub month_days: f64,
}

impl Derive {
    pub fn of(planet: &Planet) -> Derive {
        let sky = isotherm_sim::sun::Sky::new(planet);
        let period = sky.period_s();
        Derive {
            pressure_pa: planet.atmosphere.surface_pressure_pa,
            declinations: std::array::from_fn(|m| {
                sky.sun_at((m as f64 + 0.5) / 12.0 * period).declination
            }),
            month_days: period / 12.0 / 86_400.0,
        }
    }
}

/// True if the maps hold what `layer` needs in `period`. The aridity and
/// the climate class need all twelve months.
pub fn ready(maps: &Maps, layer: Layer, period: Period) -> bool {
    let period = match layer {
        Layer::Aridity | Layer::ClimateClass => Period::Year,
        _ => period,
    };
    let outputs = layer.outputs();
    !outputs.is_empty()
        && (outputs.iter()).all(|&o| maps.field(o).is_some_and(|f| f.get(period).is_some()))
}

/// The value of `layer` in one cell in `period`, or `None` before the
/// model fills it.
pub fn cell_value(
    maps: &Maps,
    derive: &Derive,
    layer: Layer,
    period: Period,
    cell: usize,
) -> Option<f32> {
    if !ready(maps, layer, period) {
        return None;
    }
    let get = |output, period| maps.field(output)?.get(period)?.get(cell).copied();
    let months = |output| -> Option<[f64; 12]> {
        let field = maps.field(output)?;
        let mut out = [0.0; 12];
        for (m, v) in out.iter_mut().enumerate() {
            *v = f64::from(*field.months[m].get(cell)?);
        }
        Some(out)
    };
    if layer == Layer::ClimateClass {
        let monthly = crate::classes::Monthly::of(maps)?;
        return Some(crate::explore::class_value(monthly.cell_class(cell)));
    }
    if layer == Layer::Aridity {
        let face_size = maps.field(Output::Temperature)?.face_size;
        let lat = cell_center(face_size, cell)[2].clamp(-1.0, 1.0).asin();
        let (t, p) = (months(Output::Temperature)?, months(Output::Precipitation)?);
        return Some(aridity(derive, lat, &t, &p, period));
    }
    if let Some(moist) = moist(layer) {
        let at = |period| -> Option<f32> {
            let q = get(Output::Humidity, period)?;
            let t = get(Output::Temperature, period)?;
            Some(moist(derive, f64::from(q), f64::from(t)))
        };
        return match period {
            Period::Month(_) => at(period),
            Period::Year => {
                let sum: Option<f32> = (0..12).map(|m| at(Period::Month(m))).sum();
                Some(sum? / 12.0)
            }
        };
    }
    match layer.flow() {
        Some(flow) => {
            let [east, north] = flow.outputs();
            Some(get(east, period)?.hypot(get(north, period)?))
        }
        None => get(layer.output()?, period),
    }
}

/// The value of `layer` in each cell in `period`, or `None` before the
/// model fills it.
pub fn layer_values(
    maps: &Maps,
    derive: &Derive,
    layer: Layer,
    period: Period,
) -> Option<Vec<f32>> {
    if !ready(maps, layer, period) {
        return None;
    }
    let get = |output| maps.field(output)?.get(period);
    if let Some(flow) = layer.flow() {
        let [east, north] = flow.outputs();
        let (east, north) = (get(east)?, get(north)?);
        return Some(east.iter().zip(north).map(|(e, n)| e.hypot(*n)).collect());
    }
    if layer == Layer::Aridity || layer == Layer::ClimateClass || moist(layer).is_some() {
        let cells = maps.field(layer.output()?)?.year.len();
        return (0..cells)
            .map(|cell| cell_value(maps, derive, layer, period, cell))
            .collect();
    }
    Some(get(layer.output()?)?.to_vec())
}

/// The value of a layer of the moisture of the air from the humidity, in
/// g/kg, and the temperature, in °C: the relative humidity from 0 to 1, or
/// the dew point or the wet-bulb temperature, in °C.
type Moist = fn(&Derive, f64, f64) -> f32;

fn moist(layer: Layer) -> Option<Moist> {
    match layer {
        Layer::Humidity => Some(|d, q, t| derived::relative_humidity(q, t, d.pressure_pa) as f32),
        Layer::DewPoint => Some(|d, q, _| derived::dew_point_c(q, d.pressure_pa) as f32),
        Layer::WetBulb => Some(|d, q, t| {
            let rh = derived::relative_humidity(q, t, d.pressure_pa);
            derived::wet_bulb_c(t, rh) as f32
        }),
        _ => None,
    }
}

/// The aridity index at the latitude `lat`, in radians, from the monthly
/// temperature `t`, in °C, and precipitation `p`, in mm/day: of the year,
/// or of one month. A place with no potential evapotranspiration has an
/// infinite index.
pub fn aridity(derive: &Derive, lat: f64, t: &[f64; 12], p: &[f64; 12], period: Period) -> f32 {
    let daylight = derive
        .declinations
        .map(|decl| derived::daylight_share(lat, decl));
    let pet = derived::thornthwaite_mm(t, &daylight, derive.month_days);
    let (rain, pet) = match period {
        Period::Month(m) => (p[m] * derive.month_days, pet[m]),
        Period::Year => (p.iter().sum::<f64>() * derive.month_days, pet.iter().sum()),
    };
    derived::aridity_index(rain, pet).map_or(f32::INFINITY, |a| a as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warm_dry_place_is_arid_and_a_wet_place_is_humid() {
        let derive = Derive::of(&Planet::earth());
        assert!(
            (derive.month_days - 30.4).abs() < 0.1,
            "{}",
            derive.month_days
        );
        // Northern summer has a declination above 0.
        assert!(derive.declinations[6] > 0.3 && derive.declinations[0] < -0.3);
        let t = [25.0; 12];
        let lat = 0.4;
        let dry = aridity(&derive, lat, &t, &[0.3; 12], Period::Year);
        assert_eq!(crate::explore::aridity_class(dry), "Arid", "{dry}");
        let wet = aridity(&derive, lat, &t, &[6.0; 12], Period::Year);
        assert_eq!(crate::explore::aridity_class(wet), "Humid", "{wet}");
        // A frozen month has no evapotranspiration.
        let cold = aridity(&derive, lat, &[-10.0; 12], &[1.0; 12], Period::Month(0));
        assert!(cold.is_infinite());
    }
}
